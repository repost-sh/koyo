use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_rpc::Caller;
use koyo_term_control::{ClientKind, ErrorCode, Handle, Hello, TermDir, TerminalSummary, Welcome};
use tokio::sync::oneshot;

use super::*;
use crate::connection::Client;
use crate::contained::TermReach;
use crate::host::tests::host;
use crate::registry::Registry;
use crate::registry::tests::record;
use crate::request::{Reply, RequestBody};
use crate::session::Ring;

/// What a terminal `name` leaves as it closes, its handle beside it.
fn closing(name: &str) -> (Remains, Handle) {
    let record = record(name, "/w/a");
    let handle = record.handle.clone();
    let summary = TerminalSummary {
        record,
        preview: String::new(),
    };
    let tail = Ring::new(0);
    let remains = Remains {
        closed_ms: 1,
        summary,
        screen: None,
        tail,
    };
    (remains, handle)
}

#[test]
fn a_closed_terminal_is_kept_for_an_agents_lease_and_known_as_closed_after() {
    let mut closed = Closed::default();
    let at = Instant::now();
    let (remains, handle) = closing("shut");
    closed.keep(remains, at);
    let last_moment = LINGER.checked_sub(Duration::from_millis(1)).unwrap();
    let within = closed.find(&handle, at + last_moment);
    assert!(matches!(within, Some(Closing::Kept(_))));
    assert!(matches!(closed.find(&handle, at + LINGER), Some(Closing::Gone)));
    assert!(closed.find(&Handle::generate(), at).is_none(), "one never closed is unknown");
}

#[test]
fn a_closed_terminal_past_the_most_kept_lets_the_oldest_go() {
    let mut closed = Closed::default();
    let at = Instant::now();
    let handles: Vec<Handle> = (0..=MOST)
        .map(|n| {
            let (remains, handle) = closing(&format!("t{n}"));
            closed.keep(remains, at);
            handle
        })
        .collect();
    assert_eq!(handles.len(), 33);
    assert!(matches!(closed.find(&handles[0], at), Some(Closing::Gone)));
    let kept = handles[1..]
        .iter()
        .all(|handle| matches!(closed.find(handle, at), Some(Closing::Kept(_))));
    assert!(kept, "the 32 closed since are kept");
}

/// A person's session with `daemon`, made in this process as a `Watch` makes one.
fn person(daemon: &Daemon) -> Arc<Client> {
    let hello = Hello::new(ClientKind::App, "test", "0");
    let id = daemon.next_client_id();
    let (client, events) = Client::new(id, (Caller::Here, TermReach::Daemon), hello, |actor| {
        Welcome {
            session: format!("{id:x}"),
            actor: actor.clone(),
            release: "0".into(),
            daemon_version: 0,
        }
    });
    drop(events);
    daemon.add_client(Arc::clone(&client));
    client
}

/// Through a daemon's requests: a terminal closed within the window is found, one closed before
/// it is not, with words saying it was closed.
#[test]
fn a_terminal_closed_longer_ago_than_the_window_is_not_found() {
    let dir = TermDir::at(Path::new(env!("KOYO_TARGET_DIR")).join("test-daemons/closed-window"));
    let host = host("/bin/sh");
    let registry = Registry::load(dir.registry(), &host);
    let (stopper, _stopping) = koyo_daemon::stopper().unwrap();
    let daemon = Arc::new(Daemon::new(dir, registry, stopper, host));
    let person = person(&daemon);
    let now = Instant::now();
    let (lately, recent) = closing("lately");
    let (long_ago, old) = closing("long-ago");
    let before = now.checked_sub(LINGER + Duration::from_millis(1)).unwrap();
    daemon.closed.lock().keep(long_ago, before);
    daemon.closed.lock().keep(lately, now);
    let get = |handle: &Handle| {
        let (answer, mut answered) = oneshot::channel();
        let reply = Reply::new(Arc::clone(&person), answer);
        let body = RequestBody::GetTerminal {
            handle: handle.clone(),
            reply,
        };
        daemon
            .request(&person, body)
            .map(|()| answered.try_recv().unwrap().unwrap())
    };
    let found = get(&recent).unwrap();
    assert_eq!((found.summary.record.handle, found.closed_ms), (recent, Some(1)));
    let refused = get(&old).unwrap_err();
    assert_eq!(refused.code, ErrorCode::TerminalNotFound);
    assert!(refused.message.contains("was closed"), "{refused:?}");
}
