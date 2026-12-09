//! Two servers in one pool, as their gateways join them (`docs/hosts.md` H9), for a move between
//! them: each server's workspace service is served on its socket, as its daemon is, and a
//! stand-in gateway on each server's gateway socket answers the pool, both servers online, and a
//! connection to the other's workspace service, which it splices to that service's socket. A
//! move's fetch goes over the connection its source opened (`crate::moves::pipe`), which this
//! program's pipe joins on the fetching server: the stub's `pipe` says the socket, the fetch and
//! the `GIT_PROTOCOL` git started it with at the gate `pipe`, and hands its input and output to
//! the FIFOs `pipes/<fetch>/up` and `down`; the test joins the source's connection on that socket
//! for it, as the pipe does, and relays the two.

use std::fs::{File, OpenOptions};
use std::net::{Shutdown, SocketAddr};
use std::os::unix::net::UnixStream;

use koyo_frame::lines::{read_frame, write_frame};
use koyo_gateway_control::{
    DAEMON_VERSION, DeviceId, Failure as Refused, LocalHello, Member, Request, Service as Reached,
    System, Welcome, framing,
};
use koyo_git::relay;
use koyo_workspace_control::protocol::{MAX_CLIENT_FRAME, MAX_SERVER_FRAME};
use koyo_workspace_control::{ClientFrame, Hello, ServerFrame, greet};

use super::*;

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
                system: Some(System::Linux),
                connected: true,
                this_device: m == n,
                behind: None,
            })
            .collect();
        let peers: Vec<(DeviceId, PathBuf)> = devices.into_iter().zip(sockets.clone()).collect();
        gateway(&server.service.gateway, members, peers);
        pipes(&server.root);
    }
    devices
}

/// Serves `server`'s workspace service on its socket, as its daemon does: the socket.
fn serve(server: &Server) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(10_000);
    let socket = server.dir.socket();
    let listener = koyo_daemon::bind(&socket).unwrap();
    let service = Arc::clone(&server.service);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            connection::spawn(&service, stream, NEXT.fetch_add(1, Ordering::Relaxed)).unwrap();
        }
    });
    socket
}

/// A stand-in gateway in `dir`: it says `members` are the pool, and connects to the workspace
/// service of each of them at its socket among `peers`.
fn gateway(dir: &GatewayDir, members: Vec<Member>, peers: Vec<(DeviceId, PathBuf)>) {
    fs::create_dir_all(dir.root()).unwrap();
    let listener = koyo_daemon::bind(&dir.socket()).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (members, peers) = (members.clone(), peers.clone());
            std::thread::spawn(move || answer_gateway(stream, &members, &peers));
        }
    });
}

fn answer_gateway(stream: UnixStream, members: &[Member], peers: &[(DeviceId, PathBuf)]) {
    let _: LocalHello = framing::read(&stream).unwrap();
    let welcome = Welcome {
        version: DAEMON_VERSION,
        release: "1.0.0".to_owned(),
    };
    framing::write(&stream, &welcome).unwrap();
    while let Ok(request) = framing::read::<Request>(&stream) {
        match request {
            Request::Pool => framing::write(&stream, &Ok::<_, Refused>(members)).unwrap(),
            Request::Connect {
                host,
                service: Reached::Workspace,
            } => {
                let (_, socket) = peers.iter().find(|(device, _)| *device == host).unwrap();
                let peer = koyo_daemon::connect(socket).unwrap();
                framing::write(&stream, &Ok::<(), Refused>(())).unwrap();
                splice(stream, &peer);
                return;
            }
            request => panic!("the gateway wasn't to be asked {request:?}"),
        }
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
/// the FIFOs of its folder in `pipes` and the connection.
fn join_fetch(line: &str, pipes: &Path) {
    let mut words = line.split_whitespace();
    let (socket, fetch) = (words.next().unwrap(), words.next().unwrap());
    let protocol = words.next().map(str::to_owned);
    let mut stream = koyo_daemon::connect(Path::new(socket)).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    greet(&mut stream, &mut reader, &Hello::new("1.0.0")).unwrap();
    let join = ClientFrame::Join {
        fetch: FetchId(fetch.to_owned()),
        protocol,
    };
    write_frame(&mut stream, &join, MAX_CLIENT_FRAME).unwrap();
    let joined = read_frame(&mut reader, MAX_SERVER_FRAME).unwrap();
    assert!(matches!(joined, Some(ServerFrame::Joined)), "{joined:?}");
    let up = File::open(pipes.join(fetch).join("up")).unwrap();
    let down = OpenOptions::new().write(true).open(pipes.join(fetch).join("down")).unwrap();
    std::thread::spawn(move || {
        let _ = relay(up, &stream);
        let _ = stream.shutdown(Shutdown::Write);
    });
    let _ = relay(reader, down);
}
