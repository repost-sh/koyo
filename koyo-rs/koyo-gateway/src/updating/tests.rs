//! Requests to update, taken by gateways of this crate's running in the test's own process, their
//! front door on loopback, each updating with a stand-in of the tests' own: from a member, which
//! hears each step; from a member while another update runs; from a stranger; from a member
//! whose client is a field ahead; and one whose last step restarts the gateway, which ends the
//! call's stream.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::Receiver;
use koyo_gateway_control::update::{Daemon, Outcome, Request, Step, Terminal};
use koyo_gateway_control::{Build, Description, Entry, KeyPair, Signer as _, System, random};
use koyo_pool_api::convert::refused;
use koyo_pool_api::failure::ErrorCode;
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use koyo_rpc::tls::{self, Expect, Identity};
use tonic::Status;

use super::{Report, Updater};
use crate::front::tls::Door;
use crate::gateway::Gateway;
use crate::net;

/// How long anything a test waits for may take.
const WAIT: Duration = Duration::from_secs(20);

/// What the stand-in does once told to go ahead.
const STEPS: [Step; 4] = [
    Step::Downloading { received: 0, of: 8 },
    Step::Downloading { received: 8, of: 8 },
    Step::Installing,
    Step::Restarting(Daemon::Terminals),
];

/// An updater of the tests' own: it would end a terminal and a chat at work, so it holds unless
/// told to go ahead; told to, it takes [`STEPS`], waits for `go` when it has one, and is done.
struct StandIn {
    go: Option<Mutex<Receiver<()>>>,
}

impl Updater for StandIn {
    fn start(&self, request: Request, mut report: Report) {
        let go = self.go.as_ref().map(|go| go.lock().unwrap().clone());
        std::thread::spawn(move || {
            if !request.end_terminals {
                return report.end(held());
            }
            for step in STEPS {
                report.step(step);
            }
            if let Some(go) = go {
                go.recv_timeout(WAIT).unwrap();
            }
            report.end(Outcome::Updated);
        });
    }
}

/// An updater whose last step restarts the gateway, which ends its process: it says it, and
/// says nothing after.
struct Restarting;

impl Updater for Restarting {
    fn start(&self, _request: Request, mut report: Report) {
        std::thread::spawn(move || {
            report.step(Step::Installed);
            report.step(Step::Restarting(Daemon::Gateway));
            drop(report);
        });
    }
}

fn held() -> Outcome {
    Outcome::Held {
        terminals: vec![Terminal {
            title: "build".to_owned(),
            folder: "/home/ana/app".to_owned(),
        }],
        chats: vec!["Fix the login".to_owned()],
    }
}

/// What the stand-in says, told to go ahead.
fn updated() -> Vec<Said> {
    let mut said: Vec<Said> = STEPS.into_iter().map(Said::Step).collect();
    said.push(Said::Ended(Outcome::Updated));
    said
}

fn build() -> Build {
    Build {
        release: "0.2.0".parse().unwrap(),
        commit: env!("KOYO_COMMIT").parse().unwrap(),
    }
}

fn request(end_terminals: bool) -> pb::UpdateRequest {
    Request {
        build: build(),
        artifacts: Vec::new(),
        end_terminals,
    }
    .into()
}

/// What a host said of an update, message after message.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    Step(Step),
    Ended(Outcome),
}

/// A folder of its own for `name`, under the checkout, empty.
fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let mut hasher = DefaultHasher::new();
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    (std::process::id(), next, name).hash(&mut hasher);
    let root = Path::new(env!("KOYO_TARGET_DIR"))
        .join("tgu")
        .join(format!("{:06x}", hasher.finish() & 0xff_ffff));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// A gateway in this process, its front door on loopback, in a folder of its own, removed when
/// dropped.
struct Host {
    gateway: Arc<Gateway>,
    address: SocketAddr,
    root: PathBuf,
    door: Option<Door>,
}

impl Host {
    fn new(name: &str, updater: impl Updater + 'static) -> Host {
        let root = scratch(name);
        let network = net::open(crate::config::NetworkKind::Loopback);
        let gateway = Gateway::in_process(&root, name, network, Some(Box::new(updater)));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let door = Door::start(&gateway, vec![listener]).unwrap();
        gateway.see_self(Some(address));
        Host {
            gateway,
            address,
            root,
            door: Some(door),
        }
    }

    /// A device of the pool, a phone's, listening nowhere: its identity.
    fn member(&self) -> Identity {
        let key = KeyPair::from_seed(&random().unwrap()).unwrap();
        let description = Description {
            name: "phone".parse().unwrap(),
            address: None,
            system: System::Ios,
            build: build(),
        };
        let entry = Entry::signed(&key, description, 1);
        self.gateway.see(key.device(), entry).unwrap();
        Identity::from_pkcs8(key.pkcs8()).unwrap()
    }

    /// Asks it to update as `request` says, as `caller`: what it said until it ended the call.
    fn update(&self, caller: &Identity, request: pb::UpdateRequest) -> Result<Vec<Said>, Status> {
        let expect = Expect::Key(*self.gateway.device().as_bytes());
        koyo_rpc::runtime().unwrap().block_on(async {
            let dialed = tls::dial(self.address, caller, expect).await.unwrap();
            let mut client = PoolServiceClient::new(dialed.channel);
            let mut said = client.update(request).await?.into_inner();
            read(&mut said).await
        })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(door) = self.door.take() {
            door.stop();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// What `said` carries until it ends, within [`WAIT`].
async fn read(said: &mut tonic::Streaming<pb::UpdateResponse>) -> Result<Vec<Said>, Status> {
    let mut heard = Vec::new();
    loop {
        let next = tokio::time::timeout(WAIT, said.message()).await.unwrap()?;
        let Some(message) = next else {
            return Ok(heard);
        };
        heard.push(match message.kind.unwrap() {
            pb::update_response::Kind::Step(step) => Said::Step(step.try_into().unwrap()),
            pb::update_response::Kind::Ended(ended) => Said::Ended(ended.try_into().unwrap()),
        });
    }
}

#[test]
fn an_update_holds_for_what_it_ends_until_told_to_go_ahead_and_says_each_step() {
    let host = Host::new("held", StandIn { go: None });
    let member = host.member();
    assert_eq!(
        host.update(&member, request(false)).unwrap(),
        vec![Said::Ended(held())]
    );
    assert_eq!(host.update(&member, request(true)).unwrap(), updated());
}

#[test]
fn a_second_update_while_one_runs_is_refused_as_updating() {
    let (go, going) = crossbeam_channel::bounded(1);
    let going = Some(Mutex::new(going));
    let host = Arc::new(Host::new("twice", StandIn { go: going }));
    let member = host.member();
    let first = std::thread::spawn({
        let (host, member) = (Arc::clone(&host), member.clone());
        move || host.update(&member, request(true))
    });
    let deadline = std::time::Instant::now() + WAIT;
    while !host.gateway.updating.load(Ordering::Acquire) {
        assert!(
            std::time::Instant::now() < deadline,
            "the first update never began"
        );
        std::thread::park_timeout(Duration::from_millis(10));
    }
    let second = host.update(&member, request(true));
    let refusal = second.expect_err("a second update ran beside the first");
    assert_eq!(refused(&refusal).code, ErrorCode::Updating);
    go.send(()).unwrap();
    assert_eq!(first.join().unwrap().unwrap(), updated());
}

#[test]
fn a_stranger_is_refused_as_not_in_the_pool() {
    let host = Host::new("stranger", StandIn { go: None });
    let key = KeyPair::from_seed(&random().unwrap()).unwrap();
    let stranger = Identity::from_pkcs8(key.pkcs8()).unwrap();
    let refusal = host.update(&stranger, request(true)).unwrap_err();
    assert_eq!(refusal.code(), tonic::Code::PermissionDenied);
    assert_eq!(refused(&refusal).code, ErrorCode::NotInPool);
}

#[test]
fn the_gateway_restarting_is_the_last_step_and_ends_the_stream() {
    let host = Host::new("restart", Restarting);
    let member = host.member();
    assert_eq!(
        host.update(&member, request(true)).unwrap(),
        vec![
            Said::Step(Step::Installed),
            Said::Step(Step::Restarting(Daemon::Gateway)),
        ]
    );
}

/// A request a client one field ahead of this gateway sends: the update's own fields and one the
/// schema doesn't have yet.
#[derive(Clone, PartialEq, prost::Message)]
struct AheadRequest {
    #[prost(message, optional, tag = "1")]
    build: Option<pb::Build>,
    #[prost(bool, tag = "3")]
    end_terminals: bool,
    #[prost(string, tag = "9")]
    later: String,
}

#[test]
fn a_client_one_field_ahead_is_answered_as_any() {
    let host = Host::new("ahead", StandIn { go: None });
    let member = host.member();
    let expect = Expect::Key(*host.gateway.device().as_bytes());
    let said = koyo_rpc::runtime().unwrap().block_on(async {
        let dialed = tls::dial(host.address, &member, expect).await.unwrap();
        let mut grpc = tonic::client::Grpc::new(dialed.channel);
        grpc.ready().await.unwrap();
        let path = "/koyo.pool.v1.PoolService/Update".parse().unwrap();
        let ahead = AheadRequest {
            build: Some(build().into()),
            end_terminals: false,
            later: "a field this gateway doesn't know".to_owned(),
        };
        let codec = tonic_prost::ProstCodec::<AheadRequest, pb::UpdateResponse>::default();
        let answered = grpc.server_streaming(tonic::Request::new(ahead), path, codec);
        let mut said = answered.await.unwrap().into_inner();
        read(&mut said).await
    });
    assert_eq!(said.unwrap(), vec![Said::Ended(held())]);
}
