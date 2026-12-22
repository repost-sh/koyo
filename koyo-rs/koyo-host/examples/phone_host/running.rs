//! The Mac's app of the phone's tests while it runs (`mac.rs`): the stand-in serving on the host's
//! control folder, and the thread that sends its followers each change a call made. Stopped, it
//! has let its folder go, so another may start there.

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use koyo_app_api::Scope;
use koyo_app_api::ops::settings::SettingsGet;
use koyo_app_api::ops::tab::TabList;
use koyo_app_api::rpc::{Follow, FollowAccounts, FollowLook, control_folder};
use koyo_app_api::stand_in::{Answer, StandIn};

use crate::host::Failed;

pub struct Running(Arc<Mutex<StandIn>>);

fn held(app: &Mutex<StandIn>) -> MutexGuard<'_, StandIn> {
    app.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Running {
    /// The app of the data folder `data`, answering with `answer`, its followers sent what they
    /// follow each time `nudged` is told.
    pub fn start(data: &Path, answer: Answer, nudged: Receiver<()>) -> Result<Running, Failed> {
        let app = StandIn::start(&control_folder(data), Scope::DEVICE.to_vec(), answer)?;
        let app = Arc::new(Mutex::new(app));
        let pushing: Weak<Mutex<StandIn>> = Arc::downgrade(&app);
        std::thread::Builder::new()
            .name("mac-app-push".into())
            .spawn(move || {
                while nudged.recv().is_ok() {
                    let Some(app) = pushing.upgrade() else {
                        return;
                    };
                    let app = held(&app);
                    app.push::<TabList>();
                    app.push::<SettingsGet>();
                    app.push::<FollowLook>();
                    app.push::<FollowAccounts>();
                }
            })?;
        Ok(Running(app))
    }

    /// Sends the followers of `F` its state now.
    pub fn push<F: Follow>(&self) {
        held(&self.0).push::<F>();
    }

    /// Stops it: every connection to it ends, and its folder is let go.
    pub fn stop(&self) {
        held(&self.0).stop();
    }
}
