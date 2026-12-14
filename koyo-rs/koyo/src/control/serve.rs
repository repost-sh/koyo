//! Where the app serves app control: its data folder's control socket, claimed as a daemon
//! claims its folder, with its build written beside the socket (another Koyo holding it leaves
//! this one without its socket), and the forwarded socket beside it, where the gateway passes the
//! calls of the pool's devices, each socket's connections accepted on a thread of its own; and
//! the window pipes it dials back for chats on other hosts, each served as the chat it's for
//! (`pipe`). Every connection is served by the services `rpc` makes for how it reached the app,
//! on the process's gRPC runtime.

use std::io;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::Arc;

use koyo_app_api::rpc::{self, control_folder};
use koyo_daemon::{Stopper, Stopping};
use koyo_rpc::Accepted;

use super::rpc::Reached;
use crate::blocking::{self, Blocking};

/// App control's sockets, while the app listens there: dropping it stops their threads, which
/// let the folder go.
pub(crate) struct Listening {
    stopper: Stopper,
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stopper.stop();
    }
}

/// Listens on the control sockets of the data folder `data`, handing every connection they take
/// to `accepted`.
pub(crate) fn listen(data: PathBuf, accepted: Accepted<Reached>) -> io::Result<Listening> {
    let (stopper, stopping) = koyo_daemon::stopper()?;
    blocking::thread("app-control", move |may| {
        serve(&data, &accepted, &Arc::new(stopping), may);
    })?;
    Ok(Listening { stopper })
}

/// Claims the control folder of `data` and hands every connection its sockets take, from this
/// user alone, to the server: the forwarded socket's on a thread of its own, as come through the
/// gateway. Until `stopping` says to stop; then lets the folder go.
fn serve(
    data: &std::path::Path,
    accepted: &Accepted<Reached>,
    stopping: &Arc<Stopping>,
    may: Blocking<'_>,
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
    match claimed.listen_forwarded(&folder) {
        Ok(forwarded) => {
            let (handing, waiting) = (accepted.clone(), Arc::clone(stopping));
            let started = blocking::thread("app-control-forwarded", move |may| {
                hand_every(&forwarded, &handing, (&waiting, &Reached::Gateway), may);
            });
            if let Err(error) = started {
                log::error!("couldn't take the gateway's calls to app control: {error}");
            }
        }
        Err(error) => log::error!("couldn't listen for the gateway's calls to app control: {error}"),
    }
    hand_every(&claimed.listener, accepted, (stopping, &Reached::Socket), may);
}

/// Hands every connection `listener` takes, from this user alone, to the server, as having
/// reached the app as `reached` says, until `stopping` says to stop.
fn hand_every(
    listener: &UnixListener,
    accepted: &Accepted<Reached>,
    (stopping, reached): (&Stopping, &Reached),
    _may: Blocking<'_>,
) {
    koyo_daemon::serve(listener, stopping, |stream| {
        if let Err(error) = accepted.hand(stream, reached.clone()) {
            log::warn!("couldn't serve a connection to app control: {error}");
        }
    });
}
