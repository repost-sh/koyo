//! The app of this host as it starts, said to the phones whose exchanges are up
//! (`front::peers`). A phone follows the app of a Mac through the gateway, and once the app quits
//! it tries again ever less often; so the gateway watches for the socket the app serves its
//! forwarded calls on, on a thread of its own, and says each time another is there and answers.
//! That the app went needs no word: what's followed of it ends.

use std::collections::BTreeSet;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::sync::Arc;

use crossbeam_channel::Receiver;

use crate::gateway::Gateway;
use crate::watch::{Changed, Watch, settle};

/// The package the app serves.
const APP: &str = "koyo.app.v1";

/// Says each start of this host's app, for as long as the gateway runs; nothing on a host with
/// none.
///
/// # Errors
/// The socket can't be watched, or the thread can't start.
pub fn start(gateway: &Arc<Gateway>) -> std::io::Result<()> {
    let Some(socket) = gateway.config.forwards.get(APP).cloned() else {
        return Ok(());
    };
    let (changes, seen) = crossbeam_channel::unbounded();
    let watch = Watch::new(changes).map_err(std::io::Error::other)?;
    let gateway = Arc::clone(gateway);
    koyo_daemon::spawn("gateway-app", move || run(&gateway, &socket, watch, &seen))
}

/// Says each app that comes to serve at `socket`, as `seen` tells of its changes.
fn run(gateway: &Gateway, socket: &Path, mut watch: Watch, seen: &Receiver<Changed>) {
    let watched = BTreeSet::from([socket.to_owned()]);
    watch.arm(&watched, &BTreeSet::new());
    let mut serving = serving(socket);
    while let Ok(first) = seen.recv() {
        settle(first, seen);
        watch.arm(&watched, &BTreeSet::new());
        let now = self::serving(socket);
        if now.is_some() && now != serving {
            gateway.peers.send_app_started();
        }
        serving = now;
    }
    log::warn!("stopped telling phones of this host's app starting");
}

/// The socket an app serves at `socket` now, by what tells it from one made there before or
/// after: none where there's none, or an app that ended left it.
fn serving(socket: &Path) -> Option<(u64, i64, i64)> {
    koyo_daemon::connect(socket).ok()?;
    let made = socket.metadata().ok()?;
    Some((made.ino(), made.ctime(), made.ctime_nsec()))
}
