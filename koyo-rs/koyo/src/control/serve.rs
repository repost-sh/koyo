//! Where the app serves app control: its data folder's control socket, claimed as a daemon
//! claims its folder, with its build written beside the socket (another Koyo holding it leaves
//! this one without its socket), its connections accepted on a thread of their own; and the
//! window pipes it dials back for chats on other hosts, each served as the chat it's for
//! (`pipe`). Every connection is served by the services `rpc` makes for how it reached the
//! app, on the process's gRPC runtime.

use std::io;
use std::path::PathBuf;

use koyo_app_api::rpc::{self, control_folder};
use koyo_daemon::Stopper;
use koyo_rpc::Accepted;

use super::rpc::Reached;
use crate::blocking::{self, Blocking};

/// App control's socket, while the app listens there: dropping it stops its thread, which lets
/// the folder go.
pub(crate) struct Listening {
    stopper: Stopper,
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stopper.stop();
    }
}

/// Listens on the control socket of the data folder `data`, handing every connection it takes
/// to `accepted`.
pub(crate) fn listen(data: PathBuf, accepted: Accepted<Reached>) -> io::Result<Listening> {
    let (stopper, stopping) = koyo_daemon::stopper()?;
    blocking::thread("app-control", move |may| {
        serve(&data, &accepted, &stopping, may);
    })?;
    Ok(Listening { stopper })
}

/// Claims the control folder of `data` and hands every connection its socket takes, from this
/// user alone, to the server, until `stopping` says to stop; then lets the folder go.
fn serve(
    data: &std::path::Path,
    accepted: &Accepted<Reached>,
    stopping: &koyo_daemon::Stopping,
    _may: Blocking<'_>,
) {
    let folder = control_folder(data);
    let claimed = match rpc::claim(&folder, env!("CARGO_PKG_VERSION")) {
        Ok(claimed) => claimed,
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
            return log::warn!("{error}; this Koyo runs without app control's socket");
        }
        Err(error) => return log::error!("couldn't serve app control: {error}"),
    };
    log::info!("app control listens on {}", folder.socket().display());
    koyo_daemon::serve(&claimed.listener, stopping, |stream| {
        if let Err(error) = accepted.hand(stream, Reached::Socket) {
            log::warn!("couldn't serve a connection to app control: {error}");
        }
    });
}
