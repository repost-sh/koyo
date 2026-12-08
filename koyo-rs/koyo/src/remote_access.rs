//! Remote access as the app keeps it (`docs/remote.md` 7.4, 10.1): whether it's on, and while it
//! is, the gateway's state as its feed last said it, which Settings → Remote access shows. Every
//! act on it is `koyo remote`'s own (`koyo_host::remote`), worked off the main thread on this
//! install's daemons and this user's service manager, so the page and the commands can't say
//! different things. A device that joined is said once, from two of the feed's snapshots under
//! the same count of this device's own joins ([`Event::Joined`]): the pool this device's own join
//! brought is where it starts from, as from the first. On a Mac, the daemons' jobs loaded over
//! SSH are taken over at launch, once the terminals they'd end may end ([`Event::TakeOver`]).
//! Another device asked to update says each step it takes ([`Updating`]), until the feed shows it
//! back on this Koyo's wire number. Read as on before the feed listed its devices, it says so
//! ([`Event::On`]), and the feed's reader reaches the gateway then, not at its next attempt. It
//! follows the pool's records of the harnesses too, which Add Host shows the host it adds by
//! (`harnesses`). Who says these to the person is the crate root's affair: this module draws
//! nothing and asks nothing.

pub mod enrolment;
pub mod harnesses;
#[cfg(any(test, feature = "visual-check"))]
pub mod stand_in;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Task};
use koyo_daemon::harnesses::record::Had;
use koyo_daemon::service::System;
use koyo_gateway_control::update::{Outcome, Step};
use koyo_gateway_control::{Code, DeviceId, JoinCode, Joined, Member, Snapshot, Status};
use koyo_host::daemons::All;
use koyo_host::remote::{self, Held, NotJoined, Refused, Remote, Running, State};

use crate::blocking::{self, Blocking};
use crate::updates;
use enrolment::Adds;

/// The release the app works remote access as.
const RELEASE: &str = env!("CARGO_PKG_VERSION");

/// Remote access, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// Not read yet.
    Reading,
    Off,
    /// On: what the gateway says of itself, and the pool's devices once its feed said them.
    On {
        status: Status,
        members: Option<Vec<Member>>,
    },
    /// Koyo can't tell, and why.
    Unknown(String),
}

/// What the person hears of remote access outside its page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A device joined the pool, said as [`joining`] says it.
    Joined(Member),
    /// Remote access was read as on, and its feed has listed no devices: the gateway answers
    /// now, so whoever follows its feed reaches it at once.
    On,
    /// This install's daemons' jobs were loaded over SSH, and taking them over ends these
    /// terminals.
    #[cfg(target_os = "macos")]
    TakeOver(Vec<Running>),
}

/// Where an update asked of another device stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Updating {
    /// Asked: it has said nothing yet.
    Asked,
    /// It took this step.
    Step(Step),
    /// It runs this Koyo's release, or ran it already, and its gateway comes back on it.
    Reconnecting,
    /// It couldn't, and why, a sentence.
    Failed(String),
}

/// This install's remote access.
pub struct RemoteAccess {
    shown: Shown,
    /// The pool as the feed last listed it, to tell who joined since: none before its first.
    known: Option<Listing>,
    /// Whether a switch is under way.
    switching: bool,
    /// Why the last act failed, until the next.
    said: Option<String>,
    /// The other devices asked to update, until the feed shows each back on this Koyo's wire
    /// number.
    updating: HashMap<DeviceId, Updating>,
    /// What adding a host over SSH can add, as this Koyo's release says (`enrolment`).
    adds: Adds,
    /// The pool's records of the harnesses, by name, as the gateway gave them: each device's of
    /// each harness it has (`koyo_daemon::harnesses::record`).
    harnesses: BTreeMap<String, Had>,
}

impl EventEmitter<Event> for RemoteAccess {}

struct TheRemoteAccess(Entity<RemoteAccess>);

impl Global for TheRemoteAccess {}

/// Keeps remote access as not read yet: [`start`] reads it, in the app that runs.
pub fn init(cx: &mut App) {
    let access = cx.new(|_| RemoteAccess {
        shown: Shown::Reading,
        known: None,
        switching: false,
        said: None,
        updating: HashMap::new(),
        adds: Adds::Reading,
        harnesses: BTreeMap::new(),
    });
    cx.set_global(TheRemoteAccess(access));
}

pub fn remote_access(cx: &App) -> Entity<RemoteAccess> {
    cx.global::<TheRemoteAccess>().0.clone()
}

/// At launch: on a Mac, takes over the jobs loaded over SSH first (`docs/remote.md` 7.4),
/// asking through [`Event::TakeOver`] while terminals run; then reads whether remote access is
/// on.
pub fn start(cx: &mut App) {
    remote_access(cx).update(cx, |access, cx| {
        #[cfg(target_os = "macos")]
        access.take_over(false, cx);
        #[cfg(not(target_os = "macos"))]
        access.read(cx);
        access.read_adds(cx);
    });
}

/// What the gateway's feed showed: `Some` snapshot, or `None` once the gateway can't be reached
/// after it was, when whether remote access is on is read again.
pub fn took(snapshot: Option<&Snapshot>, cx: &mut App) {
    remote_access(cx).update(cx, |access, cx| match snapshot {
        Some(snapshot) => access.took(snapshot.clone(), cx),
        None => access.read(cx),
    });
}

/// The pool's devices as a snapshot of the feed listed them, with the count of this device's
/// own joins they came under: what the next snapshot is compared with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    joins: u64,
    devices: Vec<DeviceId>,
}

impl Listing {
    pub fn of(snapshot: &Snapshot) -> Listing {
        Listing {
            joins: snapshot.joins,
            devices: (snapshot.members.iter())
                .map(|member| member.device)
                .collect(),
        }
    }
}

/// The devices `now` lists that `before` didn't, under the same count of this device's own
/// joins, each to be said once. None before the first, none under another count, which lists
/// the pool this device's own join brought, and never this device.
pub fn joined(before: Option<&Listing>, now: &Snapshot) -> Vec<Member> {
    let Some(before) = before.filter(|before| before.joins == now.joins) else {
        return Vec::new();
    };
    (now.members.iter())
        .filter(|member| !member.this_device && !before.devices.contains(&member.device))
        .cloned()
        .collect()
}

/// What's said as `member` joins the pool: "Felipe's iPhone joined your devices.".
pub fn joining(member: &Member) -> String {
    format!("{} joined your devices.", member.name)
}

impl RemoteAccess {
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Why the last act failed, until the next.
    pub fn said(&self) -> Option<&str> {
        self.said.as_deref()
    }

    pub fn switching(&self) -> bool {
        self.switching
    }

    /// What adding a host over SSH can add.
    pub fn adds(&self) -> &Adds {
        &self.adds
    }

    /// The command that enrols a host in this Mac's pool, with a code made for it
    /// (`enrolment`); why there's none, a sentence.
    pub fn enrolment_command(&self, cx: &App) -> Task<Result<String, String>> {
        work(cx, |remote, may| {
            let for_hosts = updates::for_hosts(may);
            let code = remote.mint_code(enrolment::CODE_LIFETIME, may)?;
            enrolment::command(RELEASE, &for_hosts, code.join_code())
        })
    }

    /// Reads what this Koyo's release gives a host it adds, off the main thread.
    fn read_adds(&mut self, cx: &mut Context<Self>) {
        let reading = blocking::spawn(cx.background_executor(), updates::for_hosts);
        cx.spawn(async move |this, cx| {
            let adds = Adds::of(&reading.await);
            (this.update(cx, |this, cx| {
                this.adds = adds;
                cx.notify();
            }))
            .ok();
        })
        .detach();
    }

    /// Where an update asked of `device` stands, if one was.
    pub fn updating(&self, device: &DeviceId) -> Option<&Updating> {
        self.updating.get(device)
    }

    /// Takes in a snapshot of the gateway's feed: remote access is on, as it says, and each
    /// device that joined since the last is said once.
    pub fn took(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        for member in joined(self.known.as_ref(), &snapshot) {
            cx.emit(Event::Joined(member));
        }
        self.known = Some(Listing::of(&snapshot));
        self.updating.retain(|device, updating| {
            let member = (snapshot.members.iter()).find(|member| member.device == *device);
            member.is_some_and(|member| {
                let back = member.connected && member.behind.is_none();
                !(back && *updating == Updating::Reconnecting)
            })
        });
        self.shown = Shown::On {
            status: snapshot.status,
            members: Some(snapshot.members),
        };
        cx.notify();
    }

    /// Reads whether remote access is on, off the main thread, keeping the devices the feed
    /// said while it stays on.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        #[expect(
            clippy::redundant_closure_for_method_calls,
            reason = "the method's path names one lifetime of the remote it's lent; the closure \
                      takes any"
        )]
        let reading = work(cx, |remote, may| remote.state(may));
        cx.spawn(async move |this, cx| {
            let state = reading.await;
            (this.update(cx, |this, cx| this.read_as(state, cx))).ok();
        })
        .detach();
    }

    fn read_as(&mut self, state: Result<State, String>, cx: &mut Context<Self>) {
        let members = match &mut self.shown {
            Shown::On { members, .. } => members.take(),
            _ => None,
        };
        self.shown = match state {
            Ok(State::Off) => Shown::Off,
            Ok(State::On(status)) => {
                if members.is_none() {
                    cx.emit(Event::On);
                }
                Shown::On { status, members }
            }
            Err(why) => Shown::Unknown(why),
        };
        cx.notify();
    }

    /// Switches remote access on or off, ending the terminals running here if `end_terminals`.
    /// Answers the terminals it would end when it wasn't told it may, and did nothing; why it
    /// failed is [`said`](Self::said).
    pub fn switch(
        &mut self,
        on: bool,
        end_terminals: bool,
        cx: &mut Context<Self>,
    ) -> Task<Option<Vec<Running>>> {
        self.switching = true;
        let switching = self.acting(
            move |remote, may| {
                if on {
                    remote.switch_on(end_terminals, may).map(drop)
                } else {
                    remote.switch_off(end_terminals, may)
                }
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let ending = switching.await;
            (this.update(cx, |this, cx| {
                this.switching = false;
                cx.notify();
            }))
            .ok();
            ending
        })
    }

    /// A code for a device to join with; why there's none is [`said`](Self::said).
    pub fn mint_code(&mut self, cx: &mut Context<Self>) -> Task<Option<Code>> {
        self.said = None;
        cx.notify();
        let minting = work(cx, |remote, may| remote.mint_code(remote::CODE_LIFETIME, may));
        cx.spawn(async move |this, cx| match minting.await {
            Ok(code) => Some(code),
            Err(why) => {
                (this.update(cx, |this, cx| {
                    this.said = Some(why);
                    cx.notify();
                }))
                .ok();
                None
            }
        })
    }

    /// Joins the pool of the host that showed `code`.
    pub fn join(&self, code: JoinCode, cx: &App) -> Task<Result<Joined, NotJoined>> {
        work(cx, move |remote, may| remote.join(code, may))
    }

    /// Removes `member` from the pool for good, as Remove on its row does; the feed says it's
    /// gone. It never ends the terminals running here: this device, removed, would switch remote
    /// access off, so while they run it stays.
    pub fn remove(&mut self, member: Member, cx: &mut Context<Self>) {
        let removing = self.acting(move |remote, may| remote.remove(&member, false, may), cx);
        removing.detach();
    }

    /// Asks `member` to update to this Koyo's release, ending what runs there if
    /// `end_terminals`: where it stands is [`updating`](Self::updating) of it, until the feed
    /// shows it back on this Koyo's wire number. Answers what it would end when it wasn't told it
    /// may, and did nothing.
    pub fn update(
        &mut self,
        member: Member,
        end_terminals: bool,
        cx: &mut Context<Self>,
    ) -> Task<Option<Held>> {
        let device = member.device;
        self.updating.insert(device, Updating::Asked);
        cx.notify();
        let (tell, mut told) = unbounded();
        let asking = work(cx, move |remote, may| {
            let artifacts = updates::host_artifacts(may).unwrap_or_default();
            let mut step = |step| drop(tell.unbounded_send(step));
            remote.update(&member, artifacts, end_terminals, &mut step, may)
        });
        cx.spawn(async move |this, cx| {
            while let Some(step) = told.next().await {
                let took = |this: &mut Self, cx: &mut Context<Self>| {
                    this.updating.insert(device, Updating::Step(step));
                    cx.notify();
                };
                this.update(cx, took).ok();
            }
            let updated = asking.await;
            let ended = this.update(cx, |this, cx| this.updated(device, updated, cx));
            ended.ok().flatten()
        })
    }

    /// `device`, asked to update, `updated` so: what it would end, if that held it.
    fn updated(
        &mut self,
        device: DeviceId,
        updated: Result<Outcome, String>,
        cx: &mut Context<Self>,
    ) -> Option<Held> {
        let held = match updated {
            Ok(Outcome::Updated | Outcome::Current) => {
                self.updating.insert(device, Updating::Reconnecting);
                None
            }
            Ok(Outcome::Held { terminals, chats }) => {
                self.updating.remove(&device);
                Some(Held { terminals, chats })
            }
            Ok(Outcome::Failed(why)) | Err(why) => {
                log::warn!("remote access: {device} didn't update: {why}");
                self.updating.insert(device, Updating::Failed(why));
                None
            }
        };
        cx.notify();
        held
    }

    /// Has the gateway keep the Mac awake while it's plugged in, or not.
    pub fn stay_awake(&mut self, on: bool, cx: &mut Context<Self>) {
        let setting = self.acting(move |remote, may| Ok(remote.stay_awake(on, may)?), cx);
        setting.detach();
    }

    /// Takes over the jobs loaded over SSH, if any were, ending the terminals running here if
    /// `end_terminals`; with some running and not told it may, asks through
    /// [`Event::TakeOver`]. Then reads remote access again.
    #[cfg(target_os = "macos")]
    pub fn take_over(&mut self, end_terminals: bool, cx: &mut Context<Self>) {
        let taking = work(cx, move |remote, may| remote.take_over(end_terminals, may));
        cx.spawn(async move |this, cx| {
            let taken = taking.await;
            (this.update(cx, |this, cx| {
                match taken {
                    Ok(true) => log::info!("remote access: took over the jobs loaded over SSH"),
                    Ok(false) => {}
                    Err(refused) => {
                        if let Some(running) = this.refused(Err(refused), cx) {
                            cx.emit(Event::TakeOver(running));
                        }
                    }
                }
                this.read(cx);
            }))
            .ok();
        })
        .detach();
    }

    /// Works `act` off the main thread, then reads remote access again: answers the terminals
    /// it would have ended, if it was refused for them; why it failed otherwise is
    /// [`said`](Self::said).
    fn acting(
        &mut self,
        act: impl FnOnce(&Remote<'_, System>, Blocking<'_>) -> Result<(), Refused> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Option<Vec<Running>>> {
        self.said = None;
        cx.notify();
        let acting = work(cx, act);
        cx.spawn(async move |this, cx| {
            let done = acting.await;
            let answered = this.update(cx, |this, cx| {
                this.read(cx);
                this.refused(done, cx)
            });
            answered.ok().flatten()
        })
    }

    /// The terminals `done` would have ended, if it was refused for them; why it failed
    /// otherwise said.
    fn refused(
        &mut self,
        done: Result<(), Refused>,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Running>> {
        let refused = done.err()?;
        match refused {
            Refused::TerminalsRun(running) => Some(running),
            Refused::Failed(why) => {
                log::warn!("remote access: {why}");
                self.said = Some(why);
                cx.notify();
                None
            }
        }
    }
}

/// Works `act` on this install's remote access, off the main thread.
fn work<T, E>(
    cx: &App,
    act: impl FnOnce(&Remote<'_, System>, Blocking<'_>) -> Result<T, E> + Send + 'static,
) -> Task<Result<T, E>>
where
    T: Send + 'static,
    E: From<String> + Send + 'static,
{
    blocking::spawn(cx.background_executor(), move |may| {
        let (daemons, manager) = All::of_this_user(may)?;
        act(&Remote::new(&daemons, &manager, RELEASE), may)
    })
}
