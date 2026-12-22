use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use crossbeam_channel::RecvTimeoutError;
use futures::StreamExt as _;
use koyo_frame::Side;

use super::*;
use crate::test_host::{Host, RELEASE};

/// How long an answer the test waits for may take.
const PATIENCE: Duration = Duration::from_secs(10);

/// `handle` attached by `client` for a new view of its own, from `since`.
fn attached(client: &TermClient, handle: &Handle, since: Option<u64>) -> Attachment {
    client
        .attach(handle, AttachOptions::new(Some(koyo_term_api::Size::cells(80, 24)), since))
        .unwrap()
}

/// What a view's stream brings next, within `PATIENCE`, said shortly.
fn next_frame(feed: &Feed) -> String {
    match feed.frames.recv_timeout(PATIENCE) {
        Ok(Frame::Output(output)) => format!(
            "output {} {}",
            output.offset,
            String::from_utf8_lossy(&output.bytes)
        ),
        Ok(Frame::Snapshot(_)) => "snapshot".to_owned(),
        Ok(Frame::Lagging) => "lagging".to_owned(),
        Ok(Frame::Refused(_)) => "refused".to_owned(),
        Err(RecvTimeoutError::Disconnected) => "ended".to_owned(),
        Err(RecvTimeoutError::Timeout) => "nothing".to_owned(),
    }
}

/// What the session tells a view next, within `PATIENCE`, said shortly.
fn next_heard(feed: &Feed) -> String {
    match feed.events.recv_timeout(PATIENCE) {
        Ok(Stream::Event(_)) => "event".to_owned(),
        Ok(Stream::Disconnected) => "disconnected".to_owned(),
        Ok(Stream::Frame(_)) => "frame".to_owned(),
        Err(RecvTimeoutError::Disconnected) => "ended".to_owned(),
        Err(RecvTimeoutError::Timeout) => "nothing".to_owned(),
    }
}

/// Every view of a terminal is attached on a stream of its own, which starts where it asked:
/// attaching it again for another view leaves the first view's stream as it is, and each
/// stream goes with its view's feed, the other's left running.
#[test]
fn every_view_of_a_terminal_has_a_stream_of_its_own() {
    let (host, attaches) = Host::new("hello");
    let let_go = host.let_go();
    let client = TermClient::over(host.connector(), "1.0.0");
    let handle = Handle::generate();
    let first = attached(&client, &handle, None);
    assert_eq!(attaches.recv_timeout(PATIENCE), Ok(None));
    assert_eq!(next_frame(&first.stream), "output 0 hello");

    host.print(" again");
    let second = attached(&client, &handle, Some(5));
    assert_ne!(first.view, second.view);
    assert_eq!(attaches.recv_timeout(PATIENCE), Ok(Some(5)), "attached for the second view");
    assert_eq!(next_frame(&second.stream), "output 5  again");
    assert!(let_go.try_recv().is_err(), "the first view's stream let go");
    assert!(first.stream.frames.try_recv().is_err(), "the second's output on the first's");

    drop(second);
    assert_eq!(let_go.recv_timeout(PATIENCE), Ok(handle.clone()), "the second's stream");
    assert!(let_go.try_recv().is_err(), "the first's stream went with it");
    drop(first);
    assert_eq!(let_go.recv_timeout(PATIENCE), Ok(handle), "the first's stream");
}

/// What the session hears of a terminal reaches every view of it, until the view is let go.
#[test]
fn what_the_session_hears_of_a_terminal_reaches_every_view_still_shown() {
    let (host, _) = Host::new("hello");
    let client = TermClient::over(host.connector(), "1.0.0");
    let handle = Handle::generate();
    let (first, second) = (
        attached(&client, &handle, None),
        attached(&client, &handle, None),
    );

    host.run_again(&handle, "hello");
    assert_eq!(next_heard(&first.stream), "event");
    assert_eq!(next_heard(&second.stream), "event");

    client.detach(&handle, first.view);
    host.run_again(&handle, "hello");
    assert_eq!(next_heard(&second.stream), "event", "the view still shown");
    assert!(first.stream.events.try_recv().is_err(), "the view let go");
}

/// A session that ended tells every view of every terminal, each to attach again, and every
/// view's stream ends with it.
#[test]
fn every_view_hears_its_session_end() {
    let (host, _) = Host::new("hello");
    let let_go = host.let_go();
    let client = TermClient::over(host.connector(), "1.0.0");
    let (one, other) = (Handle::generate(), Handle::generate());
    let (of_one, of_other) = (attached(&client, &one, None), attached(&client, &other, None));
    assert_eq!(next_frame(&of_one.stream), "output 0 hello");
    assert_eq!(next_frame(&of_other.stream), "output 0 hello");

    host.cut();
    assert_eq!(next_heard(&of_one.stream), "disconnected");
    assert_eq!(next_heard(&of_other.stream), "disconnected");
    assert_eq!(next_frame(&of_one.stream), "ended", "its stream");
    assert_eq!(next_frame(&of_other.stream), "ended", "its stream");
    let gone: HashSet<Handle> = [let_go.recv_timeout(PATIENCE), let_go.recv_timeout(PATIENCE)]
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(gone, HashSet::from([one, other]), "every stream let go");
}

/// What a subscriber heard so far.
fn heard(notices: &mut UnboundedReceiver<Notice>) -> Vec<String> {
    std::iter::from_fn(|| notices.try_recv().ok())
        .map(|notice| match notice {
            Notice::Event(_) => "event".to_owned(),
            Notice::Disconnected => "disconnected".to_owned(),
            Notice::Reachable => "reachable".to_owned(),
        })
        .collect()
}

/// What `client` lists of its daemon's terminals, connecting first if need be.
fn listed(client: &TermClient) -> Result<Vec<koyo_term_api::TerminalSummary>, ClientError> {
    client.connection_now()?.list_terminals(None)
}

/// A client of a host is handed its streams: the first call connects through one, says a
/// session was opened, and takes the host's own build as it is.
#[test]
fn a_hosts_client_connects_through_the_stream_it_is_handed() {
    let (host, _) = Host::new("");
    let client = TermClient::over(host.connector(), "1.0.0");
    let mut notices = client.subscribe();
    assert_eq!(client.presence(), Presence::Unasked);
    assert!(listed(&client).is_ok_and(|terminals| terminals.is_empty()));
    assert_eq!(client.presence(), Presence::Online);
    assert_eq!(client.welcome().unwrap().release, RELEASE);
    assert_eq!(heard(&mut notices), ["reachable"]);

    host.cut();
    let said = next(&mut notices);
    assert!(matches!(said, Some(Notice::Disconnected)), "{said:?}");
    assert_eq!(client.presence(), Presence::Offline);
    assert!(listed(&client).is_ok_and(|terminals| terminals.is_empty()));
    assert_eq!(heard(&mut notices), ["reachable"]);
}

/// No stream to be had is a host offline, and nothing is made on disk for it: the client
/// never starts a daemon.
#[test]
fn no_stream_to_a_host_is_offline_and_makes_nothing() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/no-such-host");
    let socket = folder.join("gateway.sock");
    let client = TermClient::over(move || koyo_daemon::connect(&socket), "1.0.0");
    let asked = listed(&client);
    assert!(matches!(asked, Err(ClientError::Offline(_))), "{asked:?}");
    assert_eq!(client.presence(), Presence::Offline);
    assert!(!folder.exists());
}

/// A host that lacks the calls this side makes, the session's first among them, is behind,
/// and the client says it needs this side's release.
#[test]
fn a_host_behind_says_it_needs_this_sides_release() {
    let (host, _) = Host::new("");
    host.behind();
    let client = TermClient::over(host.connector(), "1.0.0");
    let behind = Behind {
        side: Side::Host,
        needs: "1.0.0".into(),
    };
    let asked = listed(&client);
    assert!(
        matches!(&asked, Err(ClientError::Behind(said)) if *said == behind),
        "{asked:?}"
    );
    assert_eq!(client.presence(), Presence::Behind(behind));
    assert_eq!(
        asked.unwrap_err().to_string(),
        "This host needs Koyo 1.0.0 or later"
    );
}

/// A host whose daemon is older than the oldest that takes this side's calls rightly, which would
/// answer what it has otherwise, is behind too: nothing is asked of it, and the client says it
/// needs this side's release, so the person is told to update that host.
#[test]
fn a_host_whose_daemon_would_take_this_sides_calls_otherwise_is_behind() {
    let (host, _) = Host::new("");
    host.older();
    let client = TermClient::over(host.connector(), "1.0.0");
    let behind = Behind {
        side: Side::Host,
        needs: "1.0.0".into(),
    };
    let asked = listed(&client);
    assert!(matches!(&asked, Err(ClientError::Behind(said)) if *said == behind), "{asked:?}");
    assert_eq!(client.presence(), Presence::Behind(behind));
}

/// The next thing `notices` says, within `PATIENCE`.
fn next(notices: &mut UnboundedReceiver<Notice>) -> Option<Notice> {
    let (tx, timeout) = futures::channel::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let _ = crossbeam_channel::after(PATIENCE).recv();
        let _ = tx.send(());
    });
    futures::executor::block_on(async {
        match futures::future::select(notices.next(), timeout).await {
            futures::future::Either::Left((said, _)) => said,
            futures::future::Either::Right(_) => None,
        }
    })
}
