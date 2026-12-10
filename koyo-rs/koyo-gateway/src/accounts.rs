//! What a process the terminal daemon or the agent host starts on this machine is given: of
//! Claude (`koyo_gateway_control::start`), and on a host of Koyo's copies
//! (`koyo_gateway_control::as_host`). The gateway's process follows the pool's records of whom
//! this device follows (`follows`), of the accounts and of the account in use; as any changes, it
//! decides both. Of Claude, on every device alike: the account in use and its token, while the
//! pool has it (`koyo_accounts::pool::PoolView::given`); else nothing, Claude Code running on its
//! own login there. Of the copies: on a host, their programs first on the `PATH` and each copy's
//! variables, which follow from whom it follows alone. It keeps each in its file in its folder,
//! readable by its user alone, writing one only as what it says changes. Claude's goes as the
//! gateway stops: a machine whose gateway doesn't run is in no pool, and Claude Code's own login
//! serves. The copies' stays as long as the device follows its main machine, across the gateway's
//! stops, starts and updates, so a process started meanwhile still runs Koyo's copies in their
//! own folders, and the agent host, which starts again as it changes, runs on. The terminal
//! daemon and the agent host merge both into whatever they start.

use std::collections::BTreeSet;
use std::io;
use std::sync::Arc;

use crossbeam_channel::Receiver;
use koyo_accounts::pool::PoolView;
use koyo_daemon::harnesses::Copies;
use koyo_gateway_control::as_host::AsHost;
use koyo_gateway_control::kinds::{ACCOUNT, ACCOUNT_IN_USE, FOLLOWS};
use koyo_gateway_control::start::StartEnvironment;
use koyo_gateway_control::{DeviceId, Followed, GatewayDir};
use parking_lot::Mutex;

use crate::follows;
use crate::gateway::Gateway;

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

/// What the gateway follows to decide what a process started here is given.
struct Following {
    pool: PoolView,
    copies: Copies,
    /// This device, and the main machine it follows, if any.
    device: DeviceId,
    main: Option<DeviceId>,
}

impl Following {
    /// What a process started now is given of Claude: the account in use and its token, while
    /// the pool has it; else nothing.
    fn given(&self) -> StartEnvironment {
        let given = self.pool.given();
        StartEnvironment::new(given.map(|(email, token)| (email.as_str(), token.secret())))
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
    /// follows, the accounts and the account in use say, on a thread of its own, for as long as
    /// the daemon runs.
    pub fn follow(self: &Arc<Self>, gateway: &Gateway) -> io::Result<()> {
        self.state.lock().host = AsHost::read(&self.dir).unwrap_or_else(|error| {
            log::warn!("couldn't read what this device is as a host: {error}");
            None
        });
        let root = gateway.config.dir.root();
        let mut following = Following {
            pool: PoolView::default(),
            copies: Copies::in_data(root.parent().unwrap_or(root)),
            device: gateway.device(),
            main: None,
        };
        let kinds = BTreeSet::from([ACCOUNT, ACCOUNT_IN_USE, FOLLOWS]);
        let (now, heard) = gateway.follow_records(kinds);
        following.take(Followed::Taken(now), &crossbeam_channel::never());
        let this = Arc::clone(self);
        koyo_daemon::spawn("gateway-start-environment", move || {
            this.keep(&mut following, &heard);
        })
    }

    /// Writes the files as `following` says, and again each time what it follows changes.
    fn keep(&self, following: &mut Following, heard: &Receiver<Followed>) {
        loop {
            self.write(following.given(), following.as_host());
            let Ok(change) = heard.recv() else {
                break;
            };
            following.take(change, heard);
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
