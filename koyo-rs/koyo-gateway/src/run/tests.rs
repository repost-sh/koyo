//! The daemon opening to its callers, in the test's own process: a gateway on a network whose
//! first look is held back until the test lets it go.

use std::io;
use std::net::{IpAddr, TcpListener};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use koyo_pool_api::local::{Listening, Status};
use koyo_proto::gateway::v1 as gw;
use koyo_proto::gateway::v1::gateway_service_client::GatewayServiceClient;
use koyo_rpc::serve::ENDS_WITHIN;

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
    let hosts = koyo_daemon::bind(&gateway.config.dir.hosts()).unwrap();
    let (stopper, stopping) = koyo_daemon::stopper().unwrap();
    let opening = std::thread::spawn({
        let gateway = Arc::clone(&gateway);
        move || open(&gateway, (local, hosts), stopping).unwrap()
    });
    std::thread::spawn({
        let gateway = Arc::clone(&gateway);
        move || crate::feed::run(&gateway)
    });
    began.recv_timeout(WAIT).unwrap();

    let runtime = koyo_rpc::runtime().unwrap();
    let caller = UnixStream::connect(&socket).unwrap();
    let mut asking = runtime.spawn(async move {
        let (channel, _) = koyo_rpc::channel::on(caller).await.unwrap();
        let mut client = GatewayServiceClient::new(channel);
        client.get_status(gw::GetStatusRequest {}).await
    });
    let early = runtime.block_on(async { tokio::time::timeout(QUIET, &mut asking).await });
    assert!(
        early.is_err(),
        "a local caller was answered before the network was looked for: {early:?}"
    );

    go.send(()).unwrap();
    let status = runtime.block_on(async { tokio::time::timeout(WAIT, asking).await });
    let status = status.unwrap().unwrap().unwrap().into_inner().status.unwrap();
    let (mut listener, server) = opening.join().unwrap();
    let listening = Status::try_from(status).unwrap().listening;
    stopper.stop();
    if let Some(door) = listener.door.take() {
        door.stop();
    }
    server.stop_within(ENDS_WITHIN);
    let _ = std::fs::remove_dir_all(&root);
    assert!(
        matches!(&listening, Listening::At(at) if !at.is_empty() && at.iter().all(|address| address.ip().is_loopback())),
        "{listening:?}"
    );
}
