//! What a process the terminal daemon or the agent host starts on this machine is given
//! (`docs/hosts.md` 5.2; `koyo_gateway_control::start`). The gateway's process follows its role
//! (`role`), the pool's account in use and the accounts' records (`following`), and on
//! a main machine watches the machine's own Claude login, the global config Claude Code reads in
//! the login environment's home (`watch`); as any changes, it decides what a process started now
//! is given: on a main machine the account in use's token unless that login is the account
//! (`koyo_accounts::pool::token_for_start`); on a host Koyo's copies of the harnesses and the
//! account in use's token always, the person's login there never looked at. It keeps that in its
//! folder, readable by its user alone. The terminal daemon and the agent host merge it into
//! whatever they start. The file goes as the gateway stops: a machine whose gateway doesn't run is
//! in no pool, and its own login serves.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use crossbeam_channel::{Receiver, select};
use koyo_accounts::pool::{AccountKey, PoolView, machine_login, token_for_start};
use koyo_accounts::{Vars, paths};
use koyo_daemon::harnesses::{Copies, Role};
use koyo_gateway_control::kinds::{ACCOUNT, ACCOUNT_IN_USE};
use koyo_gateway_control::start::StartEnvironment;
use koyo_gateway_control::harness_role::HarnessRole;
use koyo_gateway_control::{Followed, GatewayDir};
use parking_lot::Mutex;

use crate::gateway::Gateway;
use crate::watch::{Changed, Watch, settle};

/// The file, and what it last said.
pub struct InUse {
    dir: GatewayDir,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// What the file says as this gateway last wrote it: nothing yet, so one left by a gateway
    /// that didn't stop is made right with the first decision.
    written: Option<StartEnvironment>,
    stopped: bool,
}

/// The machine's login environment, and its own Claude login as that finds it.
struct Login {
    environment: Vec<(OsString, OsString)>,
    home: PathBuf,
    vars: Vars,
}

impl Login {
    /// Where its global config may be, which a watch on a main machine watches; nowhere on a
    /// host.
    fn sought(&self, role: Role) -> BTreeSet<PathBuf> {
        match role {
            Role::Main => paths::global_config_sought_in(&self.home, &self.vars).into(),
            Role::Host => BTreeSet::new(),
        }
    }
}

/// What the gateway follows to decide what a process started here is given.
struct Following {
    pool: PoolView,
    login: Login,
    copies: Copies,
    role: HarnessRole,
}

impl Following {
    /// What a process started now is given.
    fn given(&self) -> StartEnvironment {
        let pool = &self.pool;
        match self.role.finding() {
            Role::Main => {
                let own = machine_login(&self.login.home, &self.login.vars);
                let token = token_for_start(pool, own.as_ref());
                let runs_as = if token.is_some() { pool.in_use.as_ref() } else { own.as_ref() };
                StartEnvironment::on_main(token, runs_as.map(AccountKey::name))
            }
            Role::Host => {
                let token = token_for_start(pool, None);
                let runs_as = token.and(pool.in_use.as_ref()).map(AccountKey::name);
                StartEnvironment::on_host(&self.copies, &self.login.environment, token, runs_as)
            }
        }
    }
}

impl InUse {
    /// The file in the gateway's folder `dir`.
    pub fn new(dir: &GatewayDir) -> Arc<InUse> {
        Arc::new(InUse {
            dir: dir.clone(),
            state: Mutex::default(),
        })
    }

    /// Keeps the file as the role, the pool's account in use, the accounts' records, and
    /// the machine's own login in the login environment `login` say, on a thread of its own, for
    /// as long as the daemon runs.
    pub fn follow(
        self: &Arc<Self>,
        gateway: &Gateway,
        login: &[(OsString, OsString)],
    ) -> io::Result<()> {
        let root = gateway.config.dir.root();
        let (role, roles) = gateway.role.hear();
        let mut following = Following {
            pool: PoolView::default(),
            login: Login {
                environment: login.to_vec(),
                home: koyo_daemon::harnesses::home(login),
                vars: Vars::of_login(login),
            },
            copies: Copies::in_data(root.parent().unwrap_or(root)),
            role,
        };
        let (changes, seen) = crossbeam_channel::unbounded();
        let mut watch = Watch::new(changes).map_err(io::Error::other)?;
        watch.arm(&following.login.sought(role.finding()), &BTreeSet::new());
        let (now, heard) = gateway.follow_records(BTreeSet::from([ACCOUNT_IN_USE, ACCOUNT]));
        for record in &now {
            following.pool.take(record.key(), record.value().bytes());
        }
        let this = Arc::clone(self);
        koyo_daemon::spawn("gateway-start-environment", move || {
            this.keep(&mut following, &mut watch, &heard, &seen, &roles);
        })
    }

    /// Writes the file as `following` says, and again each time what it follows changes.
    fn keep(
        &self,
        following: &mut Following,
        watch: &mut Watch,
        heard: &Receiver<Followed>,
        seen: &Receiver<Changed>,
        roles: &Receiver<HarnessRole>,
    ) {
        loop {
            self.write(&following.given());
            select! {
                recv(heard) -> change => {
                    let Ok(change) = change else {
                        break;
                    };
                    take(&mut following.pool, change, heard);
                }
                recv(seen) -> first => {
                    let Ok(first) = first else {
                        break;
                    };
                    settle(first, seen);
                }
                recv(roles) -> role => {
                    let Ok(role) = role else {
                        break;
                    };
                    following.role = role;
                }
            }
            watch.arm(&following.login.sought(following.role.finding()), &BTreeSet::new());
        }
        log::warn!("stopped deciding what a process started here is given");
    }

    /// The gateway stops: the file goes, and nothing writes it again.
    pub fn stop(&self) {
        let mut state = self.state.lock();
        state.stopped = true;
        let path = self.dir.start_environment();
        match std::fs::remove_file(&path) {
            Ok(()) => log::info!("removed what a process started here is given"),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => log::error!("couldn't remove {}: {error}", path.display()),
        }
    }

    /// Keeps `environment` in the file, unless it says it already or the gateway stopped.
    fn write(&self, environment: &StartEnvironment) {
        let mut state = self.state.lock();
        if state.stopped || state.written.as_ref() == Some(environment) {
            return;
        }
        if let Err(error) = environment.save(&self.dir) {
            let path = self.dir.start_environment();
            return log::error!("couldn't write {}: {error}", path.display());
        }
        log::info!("a process started here is given {environment:?}");
        state.written = Some(environment.clone());
    }
}

/// Takes `change` into `pool`, and every other change heard meanwhile on `heard`.
fn take(pool: &mut PoolView, change: Followed, heard: &Receiver<Followed>) {
    let mut next = Some(change);
    while let Some(change) = next {
        match change {
            Followed::Taken(records) => {
                for record in &records {
                    pool.take(record.key(), record.value().bytes());
                }
            }
            Followed::Dropped(keys) => {
                for key in &keys {
                    pool.take(key, None);
                }
            }
        }
        next = heard.try_recv().ok();
    }
}
