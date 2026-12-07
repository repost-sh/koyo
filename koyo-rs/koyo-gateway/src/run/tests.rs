//! The daemon opening to its callers, in the test's own process: a gateway on a network whose
//! first look is held back until the test lets it go.

use std::io::{self, ErrorKind, Read as _};
use std::net::{IpAddr, TcpListener};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use koyo_gateway_control::framing;
use koyo_gateway_control::{
    DAEMON_VERSION, Failure, Listening, LocalHello, Request, Status, Welcome,
};

use super::open;
use crate::gateway::Gateway;
use crate::net::{Loopback, Network, Place};

/// How long anything the test waits for may take.
const WAIT: Duration = Duration::from_secs(20);
/// How long a caller that is to hear nothing listens.
const QUIET: Duration = Duration::from_millis(300);

/// Loopback, whose first look for the network says it began and waits for the word to go on.
struct Held {
    began: Sender<()>,
    go: Receiver<()>,
    looked: AtomicBool,
}

impl Network for Held {
    fn locate(&self) -> io::Result<Option<Place>> {
        if !self.looked.swap(true, Ordering::AcqRel) {
            let _ = self.began.send(());
            let _ = self.go.recv_timeout(WAIT);
        }
        Loopback.locate()
    }

    fn listen(&self, place: &Place, port: u16) -> io::Result<Vec<TcpListener>> {
        Loopback.listen(place, port)
    }

    fn admits(&self, source: IpAddr) -> bool {
        Loopback.admits(source)
    }

    fn watch(&self, _changed: Box<dyn Fn() + Send>) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_local_caller_is_answered_once_the_network_was_looked_for_and_told_where_it_listens() {
    let root = Path::new(env!("KOYO_TARGET_DIR"))
        .join("tgo")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&root);
    let (began_tx, began) = crossbeam_channel::bounded(1);
    let (go, go_rx) = crossbeam_channel::bounded(1);
    let network = Held {
        began: began_tx,
        go: go_rx,
        looked: AtomicBool::new(false),
    };
    let gateway = Gateway::in_process(&root, "held", Box::new(network), None);
    let socket = gateway.config.dir.socket();
    let local = koyo_daemon::bind(&socket).unwrap();
    let (stopper, stopping) = koyo_daemon::stopper().unwrap();
    let opening = std::thread::spawn({
        let gateway = Arc::clone(&gateway);
        move || open(&gateway, local, stopping).unwrap()
    });
    began.recv_timeout(WAIT).unwrap();

    let caller = UnixStream::connect(&socket).unwrap();
    let hello = LocalHello {
        version: DAEMON_VERSION,
    };
    framing::write(&caller, &hello).unwrap();
    framing::write(&caller, &Request::Status).unwrap();
    caller.set_read_timeout(Some(QUIET)).unwrap();
    let heard = (&caller).read(&mut [0u8; 1]);
    assert!(
        heard.as_ref().is_err_and(|error| matches!(
            error.kind(),
            ErrorKind::WouldBlock | ErrorKind::TimedOut
        )),
        "a local caller was answered before the network was looked for: {heard:?}"
    );

    go.send(()).unwrap();
    caller.set_read_timeout(Some(WAIT)).unwrap();
    let _: Welcome = framing::read(&caller).unwrap();
    let status: Result<Status, Failure> = framing::read(&caller).unwrap();
    let mut listener = opening.join().unwrap();
    let listening = status.unwrap().listening;
    stopper.stop();
    if let Some(acceptor) = listener.acceptor.take() {
        acceptor.stop();
    }
    let _ = std::fs::remove_dir_all(&root);
    assert!(
        matches!(&listening, Listening::At(at) if !at.is_empty() && at.iter().all(|address| address.ip().is_loopback())),
        "{listening:?}"
    );
}
