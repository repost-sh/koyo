//! The accounts crate's switcher as the app runs it. All it does blocks (the Keychain, curl,
//! file locks), so it runs off the main thread, one job at a time and in order, so a switch is
//! never read halfway; what each job found goes into the view. A reading waiting takes in the
//! next one asked, and a chat's limits waiting are replaced by newer ones. The person's jobs
//! (switch, add, remove, hold) go one at a time: while one waits or runs, another is refused.
//!
//! Whether a reading sends a request is the usage store's call (`poll.rs`). After the person's
//! job the accounts are taken again from the store, and on a switch the new active account is
//! read. With a pool (`pool.rs`), a switch by hand or by auto-switch names the account in use
//! for every device, the pool's choice is the switcher's and followed, and its readings taken in,
//! each a job on the same line.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

use gpui_kit::{Context, Task};
use koyo_accounts::autoswitch::{AutoSwitchEngine, AutoSwitchSettings, TickOutcome, TickReport};
use koyo_accounts::pool::{AccountKey, PoolUsage, to_follow};
use koyo_accounts::switcher::{AccountsSnapshot, Fetch, LiveLimits, Switcher};
use koyo_accounts::usage_store::UsageEntry;
use koyo_accounts::{AccountsError, Env};

use crate::blocking;

use super::auto::Auto;
use super::model::{Provider, Slot, View};
use super::{Accounts, environment, live, reading};

/// What the switcher is asked to do.
pub enum Job {
    /// Read the active account's usage, whichever it is now, and/or another's, as the store
    /// allows, and take the accounts again; with neither, only take them.
    Read {
        active: bool,
        other: Option<String>,
    },
    Switch(Slot),
    /// Keep the Mac's login as an account.
    Add,
    Remove(Slot),
    /// Hold the account out of auto-switch, or put it back.
    Hold(Slot, bool),
    /// A chat's limits, for the account in use.
    Live(LiveLimits),
    /// The pool moved: its account in use, chosen on another device or this one, or none while
    /// the pool names none, is the switcher's choice, which the Mac's login switches to when
    /// Koyo keeps its login and it isn't the login already; its readings, by account name, when
    /// they moved, are taken in for the accounts the switcher keeps; and the accounts are taken
    /// again, each saying whether it's in use now.
    Follow {
        choice: Option<AccountKey>,
        readings: Option<BTreeMap<String, PoolUsage>>,
    },
    /// One tick of auto-switch's engine, at this threshold (`auto.rs`).
    Tick {
        engine: Arc<Mutex<AutoSwitchEngine>>,
        threshold: f64,
    },
}

impl Job {
    /// What the panel says while the person's job waits or runs; `None` for the app's own.
    pub(super) fn doing(&self) -> Option<String> {
        match self {
            Job::Read { .. } | Job::Live(_) | Job::Tick { .. } | Job::Follow { .. } => None,
            Job::Switch(slot) => Some(format!("Switching to {}…", slot.email)),
            Job::Add => Some("Adding the Mac's login…".to_owned()),
            Job::Remove(slot) => Some(format!("Removing {}…", slot.email)),
            Job::Hold(slot, true) => Some(format!("Holding {} out of auto-switch…", slot.email)),
            Job::Hold(slot, false) => Some(format!("Putting {} back…", slot.email)),
        }
    }
}

/// What a job found.
#[derive(Default)]
struct Done {
    /// The accounts after it, or why they couldn't be read; `None` when it didn't take them.
    accounts: Option<Result<AccountsSnapshot, String>>,
    /// The account in use's usage, after a chat's limits the switcher took.
    active: Option<UsageEntry>,
    /// A chat's limits the switcher didn't take: the account in use isn't one it keeps.
    heard: Option<LiveLimits>,
    /// The account the Mac's login was switched to, by hand or by auto-switch.
    switched: Option<AccountKey>,
    /// Why it failed, or what it warns of.
    said: Option<String>,
    /// What auto-switch's tick did.
    ticked: Option<TickReport>,
}

/// What an action said, and the accounts to read after it.
type Acted = (Option<String>, BTreeSet<String>);

/// An action's outcome, its failure said as "Couldn't `what`: why".
fn acted(what: &str, done: Result<Acted, AccountsError>) -> Acted {
    done.unwrap_or_else(|why| (Some(format!("Couldn't {what}: {why}")), BTreeSet::new()))
}

/// Runs `job` on `switcher`: blocking.
fn run(switcher: &Switcher, job: Job) -> Done {
    let (said, read) = match job {
        Job::Read { active, other } => {
            let current = active
                .then(|| switcher.current_account_number().ok().flatten())
                .flatten();
            (None, current.into_iter().chain(other).collect())
        }
        Job::Live(limits) => {
            let (active, said) = match switcher.adopt_live_limits(limits) {
                Ok(entry) => (entry, None),
                Err(why) => (None, Some(why.to_string())),
            };
            return Done {
                heard: active.is_none().then_some(limits),
                active,
                said,
                ..Done::default()
            };
        }
        Job::Tick { engine, threshold } => return tick(switcher, &engine, threshold),
        Job::Follow { choice, readings } => return follow(switcher, choice, readings.as_ref()),
        Job::Switch(Slot { number, email }) => {
            let (warned, read) = acted(
                &format!("switch to {email}"),
                (switcher.switch_to(&number))
                    .map(|done| (joined(&done.warnings), BTreeSet::from([number.clone()]))),
            );
            let accounts = snapshot(switcher, &read);
            return Done {
                switched: (!read.is_empty())
                    .then(|| slot_key(&accounts, &number))
                    .flatten(),
                accounts: Some(accounts),
                said: warned,
                ..Done::default()
            };
        }
        Job::Add => acted(
            "add the Mac's login",
            (switcher.add_account())
                .map(|added| (joined(&added.notices), BTreeSet::from([added.account_num]))),
        ),
        Job::Remove(Slot { number, email }) => acted(
            &format!("remove {email}"),
            (switcher.remove_account(&number)).map(|_| (None, BTreeSet::new())),
        ),
        Job::Hold(Slot { number, email }, disabled) => acted(
            &format!("change {email}"),
            (switcher.set_account_disabled(&number, disabled)).map(|_| (None, BTreeSet::new())),
        ),
    };
    Done {
        accounts: Some(snapshot(switcher, &read)),
        said,
        ..Done::default()
    }
}

/// Follows the pool: the switcher's choice is `choice`, the account in use, which the Mac's
/// login switches to when the switcher keeps its login and it isn't the login already; the pool's
/// `readings`, when given, are taken in; and the accounts are taken again, once, each saying
/// whether it's in use now.
fn follow(
    switcher: &Switcher,
    choice: Option<AccountKey>,
    readings: Option<&BTreeMap<String, PoolUsage>>,
) -> Done {
    let mut said = (readings.and_then(|readings| switcher.adopt_pool_readings(readings).err()))
        .map(|why| format!("Couldn't take in the pool's readings: {why}"));
    switcher.set_choice(choice.clone());
    let mut read = BTreeSet::new();
    if let Some(key) = choice {
        match switcher.roster() {
            Ok(roster) => {
                if let Some(number) = to_follow(&roster, &key) {
                    let (warned, moved) = acted(
                        &format!("switch to {}, the account in use", key.email),
                        (switcher.switch_to(&number))
                            .map(|done| (joined(&done.warnings), BTreeSet::from([number]))),
                    );
                    (said, read) = (warned.or(said), moved);
                }
            }
            Err(why) => said = Some(format!("Couldn't follow the account in use: {why}")),
        }
    }
    Done {
        accounts: Some(snapshot(switcher, &read)),
        said,
        ..Done::default()
    }
}

/// The pool's key of `accounts`' slot `number`.
fn slot_key(accounts: &Result<AccountsSnapshot, String>, number: &str) -> Option<AccountKey> {
    let accounts = accounts.as_ref().ok()?;
    (accounts.accounts.iter())
        .find(|account| account.slot.number == number)
        .map(|account| AccountKey::of(&account.slot.identity))
}

/// The accounts, after reading `read`'s usage as the store allows.
fn snapshot(switcher: &Switcher, read: &BTreeSet<String>) -> Result<AccountsSnapshot, String> {
    let fetch = Fetch::Only {
        only: read,
        scheduled: false,
    };
    (switcher.accounts_snapshot(fetch)).map_err(|why| why.to_string())
}

/// One tick of `engine` at `threshold`: blocking. Ticks run one at a time on the switcher's
/// line, so the lock is never contended; one poisoned by a tick that panicked stays unticked.
fn tick(switcher: &Switcher, engine: &Mutex<AutoSwitchEngine>, threshold: f64) -> Done {
    let report = engine.lock().ok().map(|mut engine| {
        engine.set_threshold(threshold);
        engine.tick()
    });
    let moved = report.as_ref().map(|report| report.outcome) == Some(TickOutcome::Switched);
    let accounts = moved.then(|| snapshot(switcher, &BTreeSet::new()));
    let current = (accounts.as_ref())
        .and_then(|accounts| accounts.as_ref().ok())
        .and_then(|accounts| accounts.current.clone());
    Done {
        switched: (accounts.as_ref().zip(current))
            .and_then(|(accounts, current)| slot_key(accounts, &current)),
        accounts,
        ticked: report,
        ..Done::default()
    }
}

fn joined(lines: &[String]) -> Option<String> {
    (!lines.is_empty()).then(|| lines.join(" "))
}

#[derive(Default)]
pub struct Service {
    /// Once the login shell has said where Claude Code keeps its login.
    switcher: Option<Arc<Switcher>>,
    /// Auto-switch, while it's on.
    pub auto: Option<Auto>,
    /// Each account's usage as the last snapshot had it, for the cadence's pick of another.
    pub entries: BTreeMap<String, UsageEntry>,
    waiting: VecDeque<Job>,
    /// The job running; dropping it, with Manage Claude accounts off, drops what it found.
    working: Option<Task<()>>,
    pub(super) heard: live::Heard,
    _making: Option<Task<()>>,
}

/// The `Env` tests hand the accounts before `crate::init`, in place of the Mac's login shell's.
#[cfg(test)]
pub struct TestEnv(pub Env);

#[cfg(test)]
impl gpui_kit::Global for TestEnv {}

/// Where the accounts' `Env` comes from.
enum Source {
    /// A test's sandbox.
    #[cfg(test)]
    Test(Env),
    /// The Mac's login shell, with Koyo's store under this folder.
    Mac(std::path::PathBuf),
}

impl Service {
    /// Starts once the login shell has been read (a test's sandbox at once); the first reading
    /// is the cadence's.
    pub fn start(cx: &mut Context<Accounts>) -> Service {
        let source = crate::settings::data_dir()
            .filter(|_| !cfg!(test))
            .map(|dir| Source::Mac(dir.join("claude-accounts")));
        #[cfg(test)]
        let source = (cx.try_global::<TestEnv>())
            .map(|TestEnv(env)| Source::Test(env.clone()))
            .or(source);
        let making = source.map(|source| {
            cx.spawn(async move |this, cx| {
                let (env, overridden_by) =
                    blocking::spawn(cx.background_executor(), move |may| match source {
                        #[cfg(test)]
                        Source::Test(env) => (Ok(env), None),
                        Source::Mac(store) => {
                            let shell = environment::read(may);
                            (Env::system(store, shell.vars), shell.overridden_by)
                        }
                    })
                    .await;
                this.update(cx, |accounts, cx| {
                    accounts.view.overridden_by = overridden_by;
                    match env {
                        Ok(env) => accounts.made(env, cx),
                        Err(why) => accounts.view.unreadable = Some(why.to_string()),
                    }
                    cx.notify();
                })
                .ok();
            })
        });
        Service {
            _making: making,
            ..Service::default()
        }
    }

    /// The switcher is on `env`.
    pub fn on(&mut self, env: Env) {
        self.switcher = Some(Arc::new(Switcher::new(env)));
    }

    /// Auto-switch's engine on the switcher at `threshold`, once it's on hand: its account in
    /// use is the switcher's, the pool's choice while the pool names one.
    pub fn engine(&self, threshold: f64) -> Option<AutoSwitchEngine> {
        let switcher = self.switcher.clone()?;
        let env = switcher.env().clone();
        Some(AutoSwitchEngine::new(
            &env,
            switcher,
            AutoSwitchSettings::new(threshold),
        ))
    }

    /// Drops the ticks waiting, with auto-switch off: one running finishes.
    pub fn drop_ticks(&mut self) {
        self.waiting.retain(|job| !matches!(job, Job::Tick { .. }));
    }

    /// Whether the switcher can be asked anything.
    pub fn on_hand(&self) -> bool {
        self.switcher.is_some()
    }

    /// Queues `job`, into a reading or a chat's limits already waiting.
    pub fn ask(&mut self, job: Job) {
        match (self.waiting.back_mut(), job) {
            (
                Some(Job::Read { active, other }),
                Job::Read {
                    active: also,
                    other: another,
                },
            ) => {
                *active |= also;
                *other = another.or(other.take());
            }
            (Some(Job::Live(waiting)), Job::Live(limits)) => *waiting = limits,
            (
                Some(Job::Follow { choice, readings }),
                Job::Follow {
                    choice: chosen,
                    readings: newer,
                },
            ) => {
                *choice = chosen;
                if newer.is_some() {
                    *readings = newer;
                }
            }
            (_, job) if job.doing().is_some() => self.waiting.push_front(job),
            (_, job) => self.waiting.push_back(job),
        }
    }
}

impl Accounts {
    /// Runs the next job waiting, unless one runs.
    pub(super) fn work(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.running.as_mut().map(|running| &mut running.service) else {
            return;
        };
        if service.working.is_some() {
            return;
        }
        let Some(switcher) = service.switcher.clone() else {
            return;
        };
        let Some(job) = service.waiting.pop_front() else {
            return;
        };
        let persons = job.doing().is_some();
        service.working = Some(cx.spawn(async move |this, cx| {
            let mut done = cx
                .background_executor()
                .spawn(async move { run(&switcher, job) })
                .await;
            this.update(cx, |accounts, cx| {
                let before = accounts.view.clone();
                let ticked = done.ticked.take();
                accounts.take(done, persons);
                if let Some(report) = ticked {
                    accounts.ticked(&report, cx);
                }
                if accounts.view != before {
                    cx.notify();
                }
                if let Some(running) = &mut accounts.running {
                    running.service.working = None;
                }
                accounts.work(cx);
            })
            .ok();
        }));
    }

    /// Puts what a job found into the view: what the person's job said replaces what the last
    /// one said; another job's only when it failed. With a pool, what the accounts say that the
    /// pool doesn't is recorded, a switch names the account in use, and a chat's limits are its
    /// reading.
    fn take(&mut self, done: Done, persons: bool) {
        let now = super::now();
        let view = &mut self.view;
        if persons {
            view.doing = None;
        }
        if persons || done.said.is_some() {
            view.said = done.said;
        }
        match done.accounts {
            Some(Ok(accounts)) => {
                take_accounts(view, &accounts, now);
                self.record_accounts(&accounts);
                if let Some(running) = &mut self.running {
                    running.service.entries = (accounts.accounts.into_iter())
                        .map(|account| (account.slot.number, account.usage))
                        .collect();
                }
            }
            Some(Err(why)) => view.unreadable = Some(why),
            None => {}
        }
        if let Some(key) = &done.switched {
            self.choose(key);
        }
        self.show_pool();
        if done.active.is_some() || done.heard.is_some() {
            self.record_heard(done.active.as_ref(), done.heard.as_ref());
        }
        if let Some(entry) = done.active
            && let Some(row) = (self.view.rows.iter_mut())
                .find(|row| row.provider == Provider::Anthropic && row.in_use)
        {
            reading::take_entry(row, &entry, now);
            if let Some(running) = &mut self.running {
                running.service.entries.insert(row.number.clone(), entry);
            }
        }
        self.seed();
    }
}

/// Replaces Anthropic rows in `view` at `now`, preserving any rows belonging to other providers.
fn take_accounts(view: &mut View, accounts: &AccountsSnapshot, now: f64) {
    let others: Vec<_> = view
        .rows
        .drain(..)
        .filter(|row| row.provider != Provider::Anthropic)
        .collect();
    view.rows = (accounts.accounts.iter())
        .map(|account| reading::row(account, now))
        .chain(others)
        .collect();
    view.unmanaged = (accounts.current.is_none())
        .then(|| accounts.live.as_ref().map(|live| live.email.clone().into()))
        .flatten();
    view.unreadable = None;
}
