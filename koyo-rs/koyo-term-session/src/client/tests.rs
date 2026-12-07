use std::path::Path;
use std::time::Duration;

use futures::StreamExt as _;
use koyo_term_wire::PROTOCOL;

use super::*;
use crate::test_host::{Host, RELEASE};

/// How long an answer the test waits for may take.
const PATIENCE: Duration = Duration::from_secs(10);

fn output(offset: u64, text: &'static str) -> Stream {
    Stream::Output(Output {
        index: 0,
        offset,
        bytes: text.into(),
    })
}

fn offsets(stream: &Receiver<Stream>) -> Vec<u64> {
    stream
        .try_iter()
        .filter_map(|stream| match stream {
            Stream::Output(output) => Some(output.offset),
            _ => None,
        })
        .collect()
}

#[test]
fn two_views_of_a_terminal_both_hear_it_and_the_last_to_go_detaches() {
    let handle = Handle::generate();
    let mut routes = Routes::default();
    let (first_tx, first) = crossbeam_channel::unbounded();
    routes.claim(0, handle.clone(), first_tx);

    assert_eq!(routes.expect(&handle), Some(0));
    routes.route(0, output(10, "snapshot"));
    let (second_tx, second) = crossbeam_channel::unbounded();
    routes.claim(0, handle.clone(), second_tx);
    routes.route(0, output(18, "after"));
    assert_eq!(offsets(&first), [10, 18]);
    assert_eq!(offsets(&second), [10, 18]);
    assert_eq!(routes.early_bytes, 0);

    assert!(!routes.release(0), "a view still shows the terminal");
    drop(first);
    routes.route(0, output(23, "still"));
    assert_eq!(offsets(&second), [23]);
    assert!(routes.release(0), "the last view let go");
    routes.route(0, output(28, "late"));
    assert!(offsets(&second).is_empty());
    assert_eq!(routes.early_bytes, 0);
}

#[test]
fn a_failed_attach_keeps_nothing_for_it() {
    let handle = Handle::generate();
    let mut routes = Routes::default();
    let (tx, shown) = crossbeam_channel::unbounded();
    routes.claim(0, handle.clone(), tx);
    let shared = routes.expect(&handle);
    routes.route(0, output(0, "kept"));
    routes.unexpect(shared);
    routes.route(0, output(4, "shown"));
    assert_eq!(offsets(&shown), [0, 4]);
    assert!(routes.early.is_empty());
    assert_eq!(routes.early_bytes, 0);
}

#[test]
fn an_unknown_terminal_expects_nothing() {
    let mut routes = Routes::default();
    assert_eq!(routes.expect(&Handle::generate()), None);
    routes.unexpect(None);
    assert!(routes.expecting.is_empty());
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

fn list() -> RequestBody {
    RequestBody::ListWorktrees
}

/// A client of a host is handed its streams: the first request connects through it, says
/// the connection was made, and takes the host's own build as it is.
#[test]
fn a_hosts_client_connects_through_the_stream_it_is_handed() {
    let (host, _) = Host::new("");
    let client = TermClient::over(host.connector(), "1.0.0");
    let mut notices = client.subscribe();
    assert_eq!(client.presence(), Presence::Unasked);
    assert!(matches!(client.request(list()), Ok(ResponseBody::Done)));
    assert_eq!(client.presence(), Presence::Online);
    assert_eq!(client.welcome().unwrap().release, RELEASE);
    assert_eq!(heard(&mut notices), ["reachable"]);

    host.cut();
    let said = next(&mut notices);
    assert!(matches!(said, Some(Notice::Disconnected)), "{said:?}");
    assert_eq!(client.presence(), Presence::Offline);
    assert!(matches!(client.request(list()), Ok(ResponseBody::Done)));
    assert_eq!(heard(&mut notices), ["reachable"]);
}

/// No stream to be had is a host offline, and nothing is made on disk for it: the client
/// never starts a daemon.
#[test]
fn no_stream_to_a_host_is_offline_and_makes_nothing() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/no-such-host");
    let socket = folder.join("gateway.sock");
    let client = TermClient::over(move || koyo_daemon::connect(&socket), "1.0.0");
    let asked = client.request(list());
    assert!(matches!(asked, Err(ClientError::Offline(_))), "{asked:?}");
    assert_eq!(client.presence(), Presence::Offline);
    assert!(!folder.exists());
}

/// A host of another protocol refuses the hello, and the client says which side is behind
/// and what it needs.
#[test]
fn a_host_of_a_later_protocol_says_this_side_needs_its_release() {
    let (host, _) = Host::new("");
    host.speak(PROTOCOL + 1);
    let client = TermClient::over(host.connector(), "1.0.0");
    let behind = Behind {
        side: koyo_frame::Side::Client,
        needs: RELEASE.into(),
    };
    let asked = client.request(list());
    assert!(
        matches!(&asked, Err(ClientError::Behind(said)) if *said == behind),
        "{asked:?}"
    );
    assert_eq!(client.presence(), Presence::Behind(behind));
    assert_eq!(asked.unwrap_err().to_string(), "Needs Koyo 9.9.0 or later");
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
