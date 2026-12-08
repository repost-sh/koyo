//! What a Claude Code or a terminal started on this machine is given of the pool's account in use
//! (`docs/hosts.md` 5.2, Tokens; `koyo_accounts::pool`). The gateway's process follows the pool's
//! account in use and the accounts' records (`following`), and watches the machine's own Claude
//! login, the global config Claude Code reads in the login environment's home (`watch`); as
//! either changes, it decides what a process started now is given
//! (`koyo_accounts::pool::token_for_start`) and keeps it in its folder, readable by its user alone
//! (`koyo_gateway_control::start`). The terminal daemon and the agent host merge it into whatever
//! they start. The file goes as the gateway stops: a machine whose gateway doesn't run is in no
//! pool, and its own login serves.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use crossbeam_channel::{Receiver, select};
use koyo_accounts::pool::{AccountKey, PoolView, machine_login, token_for_start};
use koyo_accounts::{Vars, paths};
use koyo_gateway_control::kinds::{ACCOUNT, ACCOUNT_IN_USE};
use koyo_gateway_control::start::StartEnvironment;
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

/// The machine's own Claude login as the login environment finds it.
struct Login {
    home: PathBuf,
    vars: Vars,
}

impl Login {
    /// Where its global config may be, which a watch watches.
    fn sought(&self) -> BTreeSet<PathBuf> {
        paths::global_config_sought_in(&self.home, &self.vars).into()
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

    /// Keeps the file as the pool's account in use, the accounts' records, and the machine's own
    /// login in the login environment `login` say, on a thread of its own, for as long as the
    /// daemon runs.
    pub fn follow(
        self: &Arc<Self>,
        gateway: &Gateway,
        login: &[(OsString, OsString)],
    ) -> io::Result<()> {
        let login = Login {
            home: koyo_daemon::harnesses::home(login),
            vars: Vars::of_login(login),
        };
        let (changes, seen) = crossbeam_channel::unbounded();
        let mut watch = Watch::new(changes).map_err(io::Error::other)?;
        watch.arm(&login.sought(), &BTreeSet::new());
        let (now, heard) = gateway.follow_records(BTreeSet::from([ACCOUNT_IN_USE, ACCOUNT]));
        let mut pool = PoolView::default();
        for record in &now {
            pool.take(record.key(), record.value().bytes());
        }
        let this = Arc::clone(self);
        koyo_daemon::spawn("gateway-account-in-use", move || {
            this.keep(&mut pool, &login, &mut watch, &heard, &seen);
        })
    }

    /// Writes the file as `pool` and the machine's own `login` say, and again each time either
    /// changes.
    fn keep(
        &self,
        pool: &mut PoolView,
        login: &Login,
        watch: &mut Watch,
        heard: &Receiver<Followed>,
        seen: &Receiver<Changed>,
    ) {
        loop {
            let own = machine_login(&login.home, &login.vars);
            let token = token_for_start(pool, own.as_ref());
            let runs_as = if token.is_some() { pool.in_use.as_ref() } else { own.as_ref() };
            let account = runs_as.map(AccountKey::name);
            self.write(&StartEnvironment::of(token, account));
            select! {
                recv(heard) -> change => {
                    let Ok(change) = change else {
                        break;
                    };
                    take(pool, change, heard);
                }
                recv(seen) -> first => {
                    let Ok(first) = first else {
                        break;
                    };
                    settle(first, seen);
                    watch.arm(&login.sought(), &BTreeSet::new());
                }
            }
        }
        log::warn!("stopped following the pool's account in use");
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
