//! What a process the terminal daemon or the agent host starts on this machine is given: of
//! Claude (`koyo_gateway_control::start`), and on a host of Koyo's copies
//! (`koyo_gateway_control::as_host`). The gateway's process follows the pool's records of whom
//! this device follows (`follows`), of the account in use and of the servers' Claude tokens, and
//! on a device that follows no one watches the machine's own Claude login, the global config
//! Claude Code reads in the login environment's home (`watch`); as any changes, it decides both.
//! Of Claude: on a server the account it runs as and the token the person paired it with for
//! that account (`koyo_accounts::pool::server_login`), the person's login there never looked at;
//! on a device that follows no one nothing, as its own login serves. Of the copies: on a host,
//! their programs first on the `PATH` and each copy's variables, which follow from whom it
//! follows alone. It keeps each in its file in its folder, readable by its user alone, writing
//! one only as what it says changes. Claude's goes as the gateway stops: a machine whose gateway
//! doesn't run is in no pool, and its own login serves. The copies' stays as long as the device
//! follows its main machine, across the gateway's stops, starts and updates, so a process started
//! meanwhile still runs Koyo's copies in their own folders, and the agent host, which starts
//! again as it changes, runs on. The terminal daemon and the agent host merge both into whatever
//! they start.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use crossbeam_channel::{Receiver, select};
use koyo_accounts::pool::{AccountKey, PoolView, machine_login, server_login};
use koyo_accounts::{Vars, paths};
use koyo_daemon::harnesses::Copies;
use koyo_gateway_control::as_host::AsHost;
use koyo_gateway_control::kinds::{ACCOUNT_IN_USE, CLAUDE_TOKEN, FOLLOWS};
use koyo_gateway_control::start::StartEnvironment;
use koyo_gateway_control::{DeviceId, Followed, GatewayDir};
use parking_lot::Mutex;

use crate::follows;
use crate::gateway::Gateway;
use crate::watch::{Changed, Watch, settle};

/// The files, and what they last said.
pub struct Given {
    dir: GatewayDir,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// What the account's file says as this gateway last wrote it: nothing yet, so a file left
    /// by a gateway that didn't stop is made right with the first decision.
    given: Option<StartEnvironment>,
    /// What the copies' file says as this gateway last knew it, read as it starts: a gateway
    /// started again writes it only where it says otherwise.
    host: Option<AsHost>,
    stopped: bool,
}

/// The machine's own Claude login, as its login environment finds it.
struct Login {
    home: PathBuf,
    vars: Vars,
}

impl Login {
    /// Where its global config may be, which a watch on a device that follows no one watches;
    /// nowhere on a host, following `main`.
    fn sought(&self, main: Option<DeviceId>) -> BTreeSet<PathBuf> {
        match main {
            None => paths::global_config_sought_in(&self.home, &self.vars).into(),
            Some(_) => BTreeSet::new(),
        }
    }
}

/// What the gateway follows to decide what a process started here is given.
struct Following {
    pool: PoolView,
    login: Login,
    copies: Copies,
    /// This device, and the main machine it follows, if any.
    device: DeviceId,
    main: Option<DeviceId>,
    /// The account a process started here last ran as, on a server.
    running: Option<AccountKey>,
    /// The machine's own Claude login as last read, on a device that follows no one: read as
    /// the gateway starts, as the device stops following, and as its files change.
    own: Option<AccountKey>,
}

impl Following {
    /// What a process started now is given of Claude: on a server, the account it runs as and
    /// its token there, which it runs as from then on; elsewhere nothing, Claude running as the
    /// machine's own login.
    fn given(&mut self) -> StartEnvironment {
        if self.main.is_some() {
            let login = server_login(&self.pool, self.device, self.running.as_ref());
            self.running = login.map(|(account, _)| account.clone());
            let token = login.map(|(_, token)| token.secret());
            return StartEnvironment::new(token, self.running.as_ref().map(AccountKey::name));
        }
        StartEnvironment::new(None, self.own.as_ref().map(AccountKey::name))
    }

    /// Reads the machine's own login again, on a device that follows no one; on a host none, as
    /// it isn't looked at.
    fn read_own(&mut self) {
        self.own = (self.main.is_none())
            .then(|| machine_login(&self.login.home, &self.login.vars))
            .flatten();
    }

    /// What this device is as a host: the main machine it follows, and what a process started
    /// here is given of Koyo's copies; none on a device that follows none.
    fn as_host(&self) -> Option<AsHost> {
        let given = self.copies.given();
        self.main.map(|main| AsHost { main, given })
    }

    /// Takes `change` in, and every other change heard meanwhile on `heard`.
    fn take(&mut self, change: Followed, heard: &Receiver<Followed>) {
        let device = self.device.to_string();
        let mut next = Some(change);
        while let Some(change) = next {
            match change {
                Followed::Taken(records) => {
                    for record in &records {
                        let key = record.key();
                        if key.kind == FOLLOWS && key.name.as_str() == device {
                            self.main = follows::main_in(record);
                        }
                        self.pool.take(key, record.value().bytes());
                    }
                }
                Followed::Dropped(keys) => {
                    for key in &keys {
                        if key.kind == FOLLOWS && key.name.as_str() == device {
                            self.main = None;
                        }
                        self.pool.take(key, None);
                    }
                }
            }
            next = heard.try_recv().ok();
        }
    }
}

impl Given {
    /// The files in the gateway's folder `dir`.
    pub fn new(dir: &GatewayDir) -> Arc<Given> {
        Arc::new(Given {
            dir: dir.clone(),
            state: Mutex::default(),
        })
    }

    /// Reads what the copies' file holds, then keeps the files as the main machine this device
    /// follows, the account in use, the servers' Claude tokens, and the machine's own login in the
    /// login environment `login` say, on a thread of its own, for as long as the daemon runs.
    pub fn follow(
        self: &Arc<Self>,
        gateway: &Gateway,
        login: &[(OsString, OsString)],
    ) -> io::Result<()> {
        self.state.lock().host = AsHost::read(&self.dir).unwrap_or_else(|error| {
            log::warn!("couldn't read what this device is as a host: {error}");
            None
        });
        let root = gateway.config.dir.root();
        let mut following = Following {
            pool: PoolView::default(),
            login: Login {
                home: koyo_daemon::harnesses::home(login),
                vars: Vars::of_login(login),
            },
            copies: Copies::in_data(root.parent().unwrap_or(root)),
            device: gateway.device(),
            main: None,
            running: None,
            own: None,
        };
        let kinds = BTreeSet::from([ACCOUNT_IN_USE, CLAUDE_TOKEN, FOLLOWS]);
        let (now, heard) = gateway.follow_records(kinds);
        following.take(Followed::Taken(now), &crossbeam_channel::never());
        following.read_own();
        let (changes, seen) = crossbeam_channel::unbounded();
        let mut watch = Watch::new(changes).map_err(io::Error::other)?;
        watch.arm(&following.login.sought(following.main), &BTreeSet::new());
        let this = Arc::clone(self);
        koyo_daemon::spawn("gateway-start-environment", move || {
            this.keep(&mut following, &mut watch, &heard, &seen);
        })
    }

    /// Writes the files as `following` says, and again each time what it follows changes; the
    /// watch armed again as the machine's files or the main machine change.
    fn keep(
        &self,
        following: &mut Following,
        watch: &mut Watch,
        heard: &Receiver<Followed>,
        seen: &Receiver<Changed>,
    ) {
        loop {
            self.write(following.given(), following.as_host());
            select! {
                recv(heard) -> change => {
                    let Ok(change) = change else {
                        break;
                    };
                    let was = following.main;
                    following.take(change, heard);
                    if following.main != was {
                        watch.arm(&following.login.sought(following.main), &BTreeSet::new());
                        following.read_own();
                    }
                }
                recv(seen) -> first => {
                    let Ok(first) = first else {
                        break;
                    };
                    settle(first, seen);
                    watch.arm(&following.login.sought(following.main), &BTreeSet::new());
                    following.read_own();
                }
            }
        }
        log::warn!("stopped deciding what a process started here is given");
    }

    /// The gateway stops: Claude's file goes, the copies' stays, and nothing writes them again.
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

    /// Keeps `host` in the copies' file, then `environment` in Claude's, each unless it says it
    /// already or the gateway stopped.
    fn write(&self, environment: StartEnvironment, host: Option<AsHost>) {
        let mut state = self.state.lock();
        if state.stopped {
            return;
        }
        if state.host != host {
            if let Err(error) = AsHost::save(&self.dir, host.as_ref()) {
                let path = self.dir.as_host();
                return log::error!("couldn't write {}: {error}", path.display());
            }
            log::info!("this device follows {:?}", host.as_ref().map(|host| host.main));
            state.host = host;
        }
        if state.given.as_ref() != Some(&environment) {
            if let Err(error) = environment.save(&self.dir) {
                let path = self.dir.start_environment();
                return log::error!("couldn't write {}: {error}", path.display());
            }
            log::info!("a process started here is given {environment:?}");
            state.given = Some(environment);
        }
    }
}
