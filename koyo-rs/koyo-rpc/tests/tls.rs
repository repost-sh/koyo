//! TLS between devices by their keys: a front door takes a connection on loopback and serves it
//! as the peer its handshake proved, and a device dials it, each end pinned to the other's key.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

use std::convert::Infallible;
use std::fmt::Write as _;
use std::future::{Ready, ready};
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::task::{Context, Poll};

use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder;
use hyper_util::service::TowerToHyperService;
use koyo_rpc::tls::{
    self, DialError, Dialed, Expect, Identity, Inbound, Peer, PoolPeers, client_config,
    server_config,
};
use rustls::AlertDescription;
use rustls::pki_types::ServerName;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsConnector;
use tonic::codegen::http::uri::PathAndQuery;
use tonic::codegen::{BoxFuture, http};
use tonic::server::{NamedService, UnaryService};
use tonic::service::Routes;
use tonic_prost::ProstCodec;

/// A device's identity, of a key made now.
fn device() -> Identity {
    let pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ED25519).unwrap();
    Identity::from_pkcs8(&pair.serialize_der()).unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        write!(out, "{byte:02x}").unwrap();
        out
    })
}

/// A service of a connection the door took, which says the peer its handshake proved: its key
/// and the session's exporter.
#[derive(Clone)]
struct PeerOf {
    peer: Peer,
}

impl NamedService for PeerOf {
    const NAME: &'static str = "koyo.test.Peer";
}

impl tower::Service<http::Request<tonic::body::Body>> for PeerOf {
    type Response = http::Response<tonic::body::Body>;
    type Error = Infallible;
    type Future = BoxFuture<Self::Response, Infallible>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Infallible>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: http::Request<tonic::body::Body>) -> Self::Future {
        let said = Said(self.peer);
        Box::pin(async move {
            let mut grpc = tonic::server::Grpc::new(ProstCodec::<String, ()>::default());
            Ok(grpc.unary(said, request).await)
        })
    }
}

/// Answers a call with its connection's peer, as `key exporter` in hex.
struct Said(Peer);

impl UnaryService<()> for Said {
    type Response = String;
    type Future = Ready<Result<tonic::Response<String>, tonic::Status>>;

    fn call(&mut self, _: tonic::Request<()>) -> Self::Future {
        let Said(peer) = self;
        ready(Ok(tonic::Response::new(format!(
            "{} {}",
            hex(&peer.key),
            hex(&peer.exporter)
        ))))
    }
}

/// A front door on loopback: what it says of each connection's handshake, in turn.
struct Door {
    address: SocketAddr,
    handshakes: mpsc::UnboundedReceiver<io::Result<Peer>>,
}

impl Door {
    /// A door that takes connections as `config` says, serving [`PeerOf`] on each.
    fn open(config: rustls::ServerConfig) -> Door {
        let runtime = koyo_rpc::runtime().unwrap();
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let address = listener.local_addr().unwrap();
        let config = Arc::new(config);
        let (said, handshakes) = mpsc::unbounded_channel();
        runtime.spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let (config, said) = (Arc::clone(&config), said.clone());
                tokio::spawn(async move {
                    let inbound = tls::accept(tcp, &config).await;
                    let _ = said.send(inbound.as_ref().map(|inbound| inbound.peer).map_err(copy));
                    if let Ok(Inbound { stream, peer }) = inbound {
                        let routes = Routes::new(PeerOf { peer }).prepare();
                        let _ = Builder::new(TokioExecutor::new())
                            .http2_only()
                            .serve_connection(
                                TokioIo::new(stream),
                                TowerToHyperService::new(routes),
                            )
                            .await;
                    }
                });
            }
        });
        Door {
            address,
            handshakes,
        }
    }

    /// The door of `host`'s pool, which has removed none.
    fn of(host: &Identity) -> Door {
        Door::open(server_config(host, PoolPeers::new(|_| false)).unwrap())
    }

    /// What the door said of the next connection's handshake.
    fn handshake(&mut self) -> io::Result<Peer> {
        self.handshakes.blocking_recv().unwrap()
    }
}

fn copy(error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), error.to_string())
}

/// The peer the door says `dialed` came as, `key exporter` in hex.
fn seen(dialed: &Dialed) -> String {
    let runtime = koyo_rpc::runtime().unwrap();
    runtime.block_on(async {
        let mut grpc = tonic::client::Grpc::new(dialed.channel.clone());
        grpc.ready().await.unwrap();
        let path = PathAndQuery::from_static("/koyo.test.Peer/Of");
        let answer = grpc.unary(
            tonic::Request::new(()),
            path,
            ProstCodec::<(), String>::default(),
        );
        answer.await.unwrap().into_inner()
    })
}

fn dial(door: &Door, identity: &Identity, expect: Expect) -> Result<Dialed, DialError> {
    koyo_rpc::runtime()
        .unwrap()
        .block_on(tls::dial(door.address, identity, expect))
}

#[test]
fn a_pinned_handshake_gives_both_ends_the_peer_and_the_same_exporter() {
    let (host, phone) = (device(), device());
    let mut door = Door::of(&host);
    let dialed = dial(&door, &phone, Expect::Key(host.key())).unwrap();
    assert_eq!(dialed.peer, host.key());
    let at_door = door.handshake().unwrap();
    assert_eq!(at_door.key, phone.key());
    assert_eq!(at_door.exporter, dialed.exporter);
    assert_eq!(
        seen(&dialed),
        format!("{} {}", hex(&phone.key()), hex(&dialed.exporter)),
        "a call goes over the session the handshake made"
    );
    let again = dial(&door, &phone, Expect::Key(host.key())).unwrap();
    assert_ne!(
        again.exporter, dialed.exporter,
        "each session draws its own"
    );
}

#[test]
fn a_host_of_another_key_fails_the_handshake_naming_the_key_found() {
    let (host, phone, meant) = (device(), device(), device());
    let door = Door::of(&host);
    match dial(&door, &phone, Expect::Key(meant.key())) {
        Err(DialError::WrongKey { found }) => assert_eq!(found, host.key()),
        other => panic!("dialed as {other:?}"),
    }
}

#[test]
fn a_stranger_passes_the_handshake_as_itself() {
    let (host, stranger) = (device(), device());
    let mut door = Door::of(&host);
    let dialed = dial(&door, &stranger, Expect::Any).unwrap();
    assert_eq!(
        dialed.peer,
        host.key(),
        "a join pins the key the host proved"
    );
    assert_eq!(door.handshake().unwrap().key, stranger.key());
    assert!(seen(&dialed).starts_with(&hex(&stranger.key())));
}

#[test]
fn a_removed_key_is_refused_and_the_caller_reads_it_as_removed() {
    let (host, removed, member) = (device(), device(), device());
    let gone = removed.key();
    let mut door =
        Door::open(server_config(&host, PoolPeers::new(move |key| *key == gone)).unwrap());
    assert!(matches!(
        dial(&door, &removed, Expect::Key(host.key())),
        Err(DialError::Revoked)
    ));
    assert!(door.handshake().is_err());
    assert!(dial(&door, &member, Expect::Key(host.key())).is_ok());
}

#[test]
fn a_peer_without_http2_fails_the_handshake() {
    let (host, caller) = (device(), device());
    let runtime = koyo_rpc::runtime().unwrap();
    let mut door = Door::of(&host);
    let address = door.address;
    let shake_with = |protocols: Vec<Vec<u8>>| {
        let mut config = client_config(&caller, Expect::Key(host.key())).unwrap();
        config.alpn_protocols = protocols;
        let connector = TlsConnector::from(Arc::new(config));
        runtime.block_on(async {
            let tcp = TcpStream::connect(address).await?;
            let name = ServerName::IpAddress(address.ip().into());
            connector.connect(name, tcp).await.map(drop)
        })
    };
    let other = shake_with(vec![b"http/1.1".to_vec()]).unwrap_err();
    let said = other
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>());
    assert_eq!(
        said,
        Some(&rustls::Error::AlertReceived(
            AlertDescription::NoApplicationProtocol
        ))
    );
    assert!(door.handshake().is_err());
    let _none = shake_with(Vec::new());
    let refused = door.handshake().unwrap_err();
    assert!(refused.to_string().contains("HTTP/2"), "{refused}");
    let mut without = server_config(&host, PoolPeers::new(|_| false)).unwrap();
    without.alpn_protocols.clear();
    let mute = Door::open(without);
    match dial(&mute, &caller, Expect::Key(host.key())) {
        Err(DialError::Handshake(error)) => assert!(error.to_string().contains("HTTP/2")),
        other => panic!("dialed as {other:?}"),
    }
}
