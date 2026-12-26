//! What the client's tests share: a host's folder of the test's own, and a stand-in host that
//! serves the host's wire there as the test says (`koyo_chat_api::stand_in`).

use std::sync::atomic::{AtomicUsize, Ordering};

use koyo_agent::HOST_VERSION;
use koyo_chat_api::stand_in::{Call, Reply, StandIn};
use koyo_daemon::DaemonDir;

/// The release the tests' clients say they came with.
pub const RELEASE: &str = "1.0.0";

/// The release a stand-in host says it came with.
pub const HOST_RELEASE: &str = "0.9.0";

/// A host's folder of the test's own, under the checkout's ignored `.superpowers/t`, its socket
/// right in it: reached by the way from the package however deep the checkout is
/// (`koyo_daemon::socket_address`).
pub fn scratch() -> DaemonDir {
    static MADE: AtomicUsize = AtomicUsize::new(0);
    let made = MADE.fetch_add(1, Ordering::Relaxed);
    let checkout = std::fs::canonicalize(env!("KOYO_CHECKOUT")).unwrap();
    let root = checkout
        .join(".superpowers/t")
        .join(format!("ra{}-{made}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    DaemonDir::new(root, "host")
}

/// A stand-in host of this build listening in `dir`, answering as `answer` says.
pub fn stand_in(
    dir: &DaemonDir,
    answer: impl Fn(&Call) -> Reply + Send + Sync + 'static,
) -> StandIn {
    stand_in_of(dir, HOST_VERSION, answer)
}

/// A stand-in host of the build `version` listening in `dir`, answering as `answer` says: it
/// wrote its build beside its socket before it listened, as the host does.
pub fn stand_in_of(
    dir: &DaemonDir,
    version: u32,
    answer: impl Fn(&Call) -> Reply + Send + Sync + 'static,
) -> StandIn {
    let build = format!("daemon {version}\nrelease {HOST_RELEASE}\n");
    std::fs::write(dir.version(), build).unwrap();
    let listener = koyo_daemon::bind(&dir.socket()).unwrap();
    StandIn::serve(listener, answer).unwrap()
}

/// Answers every call done, saying only when, as a chat read is.
pub fn done(_: &Call) -> Reply {
    Reply::of(serde_json::json!({ "at": "2026-11-03T18:00:00.000Z" }))
}
