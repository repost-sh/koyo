//! Requests to update, taken by gateways of this crate's running in the test's own process on
//! loopback, each updating with a stand-in of the tests' own: from a member speaking another
//! wire number, by hand; from a stranger; and from a local client, through another gateway.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::update::{
    Ask, Asking, Daemon, Opening, Outcome, Proven, Refused, Request, Said, Step, Terminal,
};
use koyo_gateway_control::{
    Build, Challenge, Client, Description, DeviceId, Entry, GatewayDir, KeyPair, Label, Side,
    Signer as _, System, Transcript, WIRE, random,
};

use super::{Report, Updater};
use crate::gateway::Gateway;
use crate::inbound::Acceptor;
use crate::{local, net};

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
/// told to go ahead, and then takes [`STEPS`] and is done.
struct StandIn;

impl Updater for StandIn {
    fn start(&self, request: Request, mut report: Report) {
        std::thread::spawn(move || {
            if !request.end_terminals {
                return report.end(held());
            }
            for step in STEPS {
                report.step(step);
            }
            report.end(Outcome::Updated);
        });
    }
}

fn held() -> Outcome {
    Outcome::Held {
        terminals: vec![Terminal {
            name: "build".to_owned(),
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

fn request(end_terminals: bool) -> Request {
    Request {
        version: "0.2.0".parse().unwrap(),
        artifacts: Vec::new(),
        end_terminals,
    }
}

/// A folder of its own for `name`, under the checkout, empty, named by a few digits of a hash:
/// a Unix socket's path holds about a hundred bytes.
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
    std::fs::canonicalize(&root).unwrap()
}

/// A gateway in this process, listening on loopback, in a folder of its own, removed when
/// dropped.
struct Host {
    gateway: Arc<Gateway>,
    address: SocketAddr,
    root: PathBuf,
    acceptor: Option<Acceptor>,
}

impl Host {
    fn new(name: &str, updater: Option<Box<dyn Updater>>) -> Host {
        let root = scratch(name);
        let network = net::open(crate::config::NetworkKind::Loopback);
        let gateway = Gateway::in_process(&root, name, network, updater);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let acceptor = Acceptor::start(&gateway, vec![listener]).unwrap();
        gateway.see_self(Some(address));
        Host {
            gateway,
            address,
            root,
            acceptor: Some(acceptor),
        }
    }

    fn device(&self) -> DeviceId {
        self.gateway.device()
    }

    /// Takes `device`'s word on itself into its pool, as a join would.
    fn knows(&self, device: DeviceId, entry: Entry) {
        self.gateway.see(device, entry).unwrap();
    }

    /// A local client of it, as the app's, on a socket in its folder.
    fn client(&self) -> Client {
        let dir = GatewayDir::at(self.root.join("local"));
        std::fs::create_dir_all(dir.root()).unwrap();
        let _ = std::fs::remove_file(dir.socket());
        let listener = UnixListener::bind(dir.socket()).unwrap();
        let gateway = Arc::clone(&self.gateway);
        std::thread::spawn(move || {
            if let Some(stream) = listener.incoming().flatten().next() {
                local::serve(&gateway, &stream);
            }
        });
        Client::connect(&dir).unwrap()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(acceptor) = self.acceptor.take() {
            acceptor.stop();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A member's key and its word on itself: a phone's, listening nowhere.
fn member() -> (KeyPair, Entry) {
    let key = KeyPair::from_seed(&random().unwrap()).unwrap();
    let description = Description {
        name: "phone".parse().unwrap(),
        address: None,
        system: System::Ios,
        build: Build {
            release: "9.9".parse().unwrap(),
            commit: "9".repeat(40).parse().unwrap(),
        },
    };
    let entry = Entry::signed(&key, description, 1);
    (key, entry)
}

/// Asks `host` to update as `request` says, by hand, as a device of `key` whose hello is of wire
/// `wire`: what the host said, until it ended the connection.
fn asked_by_hand(key: &KeyPair, wire: u32, host: &Host, request: Request) -> Vec<Said> {
    let stream = TcpStream::connect(host.address).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let challenge = Challenge::from_bytes([4; 32]);
    let opening = Opening {
        wire,
        release: "9.9".parse().unwrap(),
        update: Asking {
            key: key.device(),
            challenge,
        },
    };
    framing::write(&stream, &opening).unwrap();
    let proven: Proven = framing::read(&stream).unwrap();
    let transcript = Transcript {
        caller: key.device(),
        caller_address: stream.local_addr().unwrap(),
        host: proven.key,
        host_address: stream.peer_addr().unwrap(),
    };
    let signed = transcript.message(Label::Update, Side::Host, &challenge);
    assert_eq!(proven.key, host.device());
    assert!(proven.key.verifies(&signed, &proven.proof));
    let ask = Ask {
        proof: key.sign(&transcript.message(Label::Update, Side::Caller, &proven.challenge)),
        version: request.version,
        artifacts: request.artifacts,
        end_terminals: request.end_terminals,
    };
    framing::write(&stream, &ask).unwrap();
    let mut said = Vec::new();
    loop {
        match framing::read(&stream) {
            Ok(frame) => said.push(frame),
            Err(FrameError::Closed) => return said,
            Err(error) => panic!("the host's answer broke off: {error}"),
        }
    }
}

#[test]
fn a_member_on_another_wire_number_has_a_host_update_whichever_side_is_behind() {
    let host = Host::new("host", Some(Box::new(StandIn)));
    let (key, entry) = member();
    host.knows(key.device(), entry);
    for wire in [WIRE + 1, WIRE - 1] {
        assert_eq!(
            asked_by_hand(&key, wire, &host, request(true)),
            updated(),
            "asked on wire {wire}"
        );
    }
}

#[test]
fn a_caller_not_in_the_pool_is_told_so_and_nothing_more() {
    let host = Host::new("host", Some(Box::new(StandIn)));
    let (stranger, _) = member();
    assert_eq!(
        asked_by_hand(&stranger, WIRE, &host, request(true)),
        [Said::Refused(Refused::NotInPool)]
    );
}

#[test]
fn an_update_holds_for_what_it_ends_until_told_to_go_ahead_and_the_local_client_hears_each_step() {
    let alpha = Host::new("alpha", None);
    let beta = Host::new("beta", Some(Box::new(StandIn)));
    alpha.knows(beta.device(), beta.gateway.own_entry());
    beta.knows(alpha.device(), alpha.gateway.own_entry());
    let heard = |end_terminals: bool| -> Vec<Said> {
        let updating = alpha.client().update(beta.device(), request(end_terminals));
        updating.unwrap().map(Result::unwrap).collect()
    };
    assert_eq!(heard(false), [Said::Ended(held())]);
    assert_eq!(heard(true), updated());
}
