//! Each server's stand-in gateway, in its gateway folder ([`Gateway`]): on its own socket it opens
//! and closes the containers' doors the service asks it to, keeping what it was asked. Two servers
//! are joined in one pool for a move between them ([`join`]): each server's workspace service is
//! served on its socket, as its daemon is, and each one's gateway answers the pool on its own
//! socket, both servers online, and on its hosts socket passes each connection on to the other
//! server's workspace service, the one host the server reaches, as bytes, which carry the calls
//! whatever host their `:authority` names. A
//! move's fetch goes over the stream its source opened (`crate::moves::pipe`), which this
//! program's pipe joins on the fetching server: the stub's `pipe` says the socket, the fetch and
//! the `GIT_PROTOCOL` git started it with at the gate `pipe`, and hands its input and output to
//! the FIFOs `pipes/<fetch>/up` and `down`; the test joins the source's stream on that socket for
//! it, as the pipe does, and relays the two.

use std::fs::{File, OpenOptions};
use std::net::{Shutdown, SocketAddr};
use std::os::unix::net::UnixStream;
use std::pin::Pin;
use std::sync::Arc;

use koyo_gateway_control::local::Member;
use koyo_gateway_control::{Build, DeviceId, System};
use koyo_git::relay;
use koyo_proto::gateway::v1 as gw;
use koyo_proto::gateway::v1::gateway_service_server::{GatewayService, GatewayServiceServer};
use tonic::service::Routes;
use tonic::{Request, Response, Status, Streaming};

use super::*;

/// A server's stand-in gateway, until the test ends.
pub(super) struct Gateway {
    state: Arc<State>,
}

/// What a stand-in gateway answers, and what it was asked.
#[derive(Default)]
struct State {
    /// The pool's members, once the server is joined to another.
    members: Mutex<Vec<gw::Member>>,
    /// The workspace service of the other server of the pool, which the hosts socket reaches.
    other: Mutex<Option<PathBuf>>,
    /// Each door it was asked to open or close, as `open <name>` or `close <name>`, in order.
    doors: Mutex<Vec<String>>,
}

impl Gateway {
    /// A stand-in gateway in `dir`, alone in its pool.
    pub(super) fn start(dir: &GatewayDir) -> Gateway {
        fs::create_dir_all(dir.root()).unwrap();
        let state = Arc::new(State::default());
        let listener = koyo_daemon::bind(&dir.socket()).unwrap();
        let answering = StandIn {
            state: Arc::clone(&state),
        };
        let server = koyo_rpc::serve::Server::start(move |_: &Origin| {
            Routes::new(GatewayServiceServer::new(answering.clone()))
        })
        .unwrap();
        std::thread::spawn(move || server.accepted().hand_every(&listener, &Origin::Here));
        let hosts = koyo_daemon::bind(&dir.hosts()).unwrap();
        let passing = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in hosts.incoming().flatten() {
                let Some(other) = passing.other.lock().clone() else {
                    continue;
                };
                let peer = koyo_daemon::connect(&other).unwrap();
                std::thread::spawn(move || splice(stream, &peer));
            }
        });
        Gateway { state }
    }

    /// Each door it was asked to open or close, as `open <name>` or `close <name>`, in order.
    pub(super) fn doors(&self) -> Vec<String> {
        self.state.doors.lock().clone()
    }
}

/// Joins `servers` in one pool, each served on its socket and reached through its stand-in
/// gateway, each fetch to it joined as its pipe joins one: their devices, in their order.
pub(super) fn join(servers: [&Server; 2]) -> [DeviceId; 2] {
    let devices = [DeviceId::from_bytes([1; 32]), DeviceId::from_bytes([2; 32])];
    let sockets = servers.map(serve);
    for (n, server) in servers.iter().enumerate() {
        let members: Vec<Member> = (0..2)
            .map(|m| Member {
                device: devices[m],
                name: format!("vmi-{m}"),
                address: Some(SocketAddr::from(([127, 0, 0, 1], 4100))),
                system: System::Linux,
                build: Build {
                    release: "1.0.0".parse().unwrap(),
                    commit: "0".repeat(40).parse().unwrap(),
                },
                connected: true,
                this_device: m == n,
            })
            .collect();
        *server.gateway.state.members.lock() = members.into_iter().map(Into::into).collect();
        *server.gateway.state.other.lock() = Some(sockets[1 - n].clone());
        pipes(&server.root);
    }
    devices
}

/// Serves `server`'s workspace service on its socket, as its daemon does: the socket.
fn serve(server: &Server) -> PathBuf {
    let socket = server.dir.socket();
    let listener = koyo_daemon::bind(&socket).unwrap();
    let accepted = server.served.accepted().clone();
    std::thread::spawn(move || accepted.hand_every(&listener, &Origin::Here));
    socket
}

/// A gateway that answers the pool's members and the doors, and nothing else.
#[derive(Clone)]
struct StandIn {
    state: Arc<State>,
}

type Answer<T> = Result<Response<T>, Status>;
type Answers<T> = Pin<Box<dyn tokio_stream::Stream<Item = Result<T, Status>> + Send>>;

/// What the stand-in answers a call it wasn't to be asked.
fn unasked<T>(call: &str) -> Result<T, Status> {
    Err(Status::unimplemented(format!("the stand-in gateway wasn't to be asked {call}")))
}

#[tonic::async_trait]
impl GatewayService for StandIn {
    type FollowGatewayStream = Answers<gw::FollowGatewayResponse>;
    type WriteRecordsStream = Answers<gw::WriteRecordsResponse>;
    type ListRecordsStream = Answers<gw::ListRecordsResponse>;
    type FollowRecordsStream = Answers<gw::FollowRecordsResponse>;
    type ReadContentsStream = Answers<gw::ReadContentsResponse>;

    async fn list_members(
        &self,
        _: Request<gw::ListMembersRequest>,
    ) -> Answer<gw::ListMembersResponse> {
        Ok(Response::new(gw::ListMembersResponse {
            members: self.state.members.lock().clone(),
        }))
    }

    async fn get_status(&self, _: Request<gw::GetStatusRequest>) -> Answer<gw::GetStatusResponse> {
        unasked("its status")
    }

    async fn follow_gateway(
        &self,
        _: Request<gw::FollowGatewayRequest>,
    ) -> Answer<Self::FollowGatewayStream> {
        unasked("to be followed")
    }

    async fn mint_code(&self, _: Request<gw::MintCodeRequest>) -> Answer<gw::MintCodeResponse> {
        unasked("for a code")
    }

    async fn join_pool(&self, _: Request<gw::JoinPoolRequest>) -> Answer<gw::JoinPoolResponse> {
        unasked("to join")
    }

    async fn remove_device(
        &self,
        _: Request<gw::RemoveDeviceRequest>,
    ) -> Answer<gw::RemoveDeviceResponse> {
        unasked("to remove a device")
    }

    async fn set_stay_awake(
        &self,
        _: Request<gw::SetStayAwakeRequest>,
    ) -> Answer<gw::SetStayAwakeResponse> {
        unasked("to stay awake")
    }

    async fn write_records(
        &self,
        _: Request<Streaming<gw::WriteRecordsRequest>>,
    ) -> Answer<Self::WriteRecordsStream> {
        unasked("to write records")
    }

    async fn list_records(
        &self,
        _: Request<gw::ListRecordsRequest>,
    ) -> Answer<Self::ListRecordsStream> {
        unasked("for records")
    }

    async fn follow_records(
        &self,
        _: Request<gw::FollowRecordsRequest>,
    ) -> Answer<Self::FollowRecordsStream> {
        unasked("to follow records")
    }

    async fn read_contents(
        &self,
        _: Request<gw::ReadContentsRequest>,
    ) -> Answer<Self::ReadContentsStream> {
        unasked("for contents")
    }

    async fn open_door(&self, asked: Request<gw::OpenDoorRequest>) -> Answer<gw::OpenDoorResponse> {
        let container = asked.into_inner().container;
        self.state.doors.lock().push(format!("open {container}"));
        Ok(Response::new(gw::OpenDoorResponse {}))
    }

    async fn close_door(&self, asked: Request<gw::CloseDoorRequest>) -> Answer<gw::CloseDoorResponse> {
        let container = asked.into_inner().container;
        self.state.doors.lock().push(format!("close {container}"));
        Ok(Response::new(gw::CloseDoorResponse {}))
    }

    async fn shutdown(&self, _: Request<gw::ShutdownRequest>) -> Answer<gw::ShutdownResponse> {
        unasked("to stop")
    }
}

/// Carries what each of `one` and `other` reads to the other, until each ends.
fn splice(one: UnixStream, other: &UnixStream) {
    let (into_one, into_other) = (one.try_clone().unwrap(), other.try_clone().unwrap());
    std::thread::spawn(move || pour(&one, &into_other));
    pour(other, &into_one);
}

fn pour(from: &UnixStream, to: &UnixStream) {
    let _ = relay(from, to);
    let _ = to.shutdown(Shutdown::Write);
}

/// Joins each fetch the stub's `pipe` says at the gate `pipe` of the server at `root`, as the
/// module says.
fn pipes(root: &Path) {
    let gate = root.join("gates/pipe");
    assert!(Command::new("mkfifo").arg(&gate).status().unwrap().success());
    let pipes = root.join("pipes");
    std::thread::spawn(move || {
        loop {
            for line in fs::read_to_string(&gate).unwrap().lines() {
                let (line, pipes) = (line.to_owned(), pipes.clone());
                std::thread::spawn(move || join_fetch(&line, &pipes));
            }
        }
    });
}

/// Joins the fetch `line` says, on the socket it names, as this program's pipe does, and relays
/// the FIFOs of its folder in `pipes` and the stream.
fn join_fetch(line: &str, pipes: &Path) {
    let mut words = line.split_whitespace();
    let (socket, fetch) = (words.next().unwrap(), words.next().unwrap());
    let protocol = words.next().map(str::to_owned);
    let stream = koyo_daemon::connect(Path::new(socket)).unwrap();
    let client = Workspace::on(stream, "1.0.0").unwrap();
    let (incoming, outgoing) = client.join(&FetchId(fetch.to_owned()), protocol).unwrap();
    let up = File::open(pipes.join(fetch).join("up")).unwrap();
    let down = OpenOptions::new().write(true).open(pipes.join(fetch).join("down")).unwrap();
    std::thread::spawn(move || relay(up, outgoing));
    let _ = relay(incoming, down);
}
