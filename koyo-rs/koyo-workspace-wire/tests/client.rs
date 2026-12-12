//! The client against a service of the test's own on the other end of a socket pair: what the
//! client sends, and what it makes of each answer.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use koyo_frame::{Behind, Side, lines};
use koyo_workspace_wire::protocol::{MAX_CLIENT_FRAME, MAX_SERVER_FRAME};
use koyo_workspace_wire::{
    Client, ClientError, ClientFrame, DAEMON_VERSION, Followed, Head, Hello, Key, Notice, PROTOCOL,
    Project, Projects, Request, ServerFrame, Welcome, Worktree, WorktreeId,
};
use serde_json::json;

const WAIT: Duration = Duration::from_secs(10);

/// The service's ends of the connections the client makes, one per connect.
struct Fake {
    ends: Receiver<UnixStream>,
}

impl Fake {
    /// The fake, and a client whose every connect makes a pair and hands the fake its end.
    fn new() -> (Fake, Arc<Client>) {
        let (tx, ends) = channel();
        let tx = Mutex::new(tx);
        let client = Client::over(
            move || {
                let (client, service) = UnixStream::pair()?;
                let _ = tx.lock().unwrap().send(service);
                Ok(client)
            },
            "1.9.0",
        );
        (Fake { ends }, Arc::new(client))
    }

    /// The service's end of the next connection the client makes.
    fn next(&self) -> Service {
        let stream = self.ends.recv_timeout(WAIT).unwrap();
        Service {
            reader: BufReader::new(stream.try_clone().unwrap()),
            writer: stream,
        }
    }
}

struct Service {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Service {
    fn read(&mut self) -> ClientFrame {
        let line = lines::read_line(&mut self.reader, MAX_CLIENT_FRAME)
            .unwrap()
            .unwrap();
        serde_json::from_slice(&line).unwrap()
    }

    fn send(&mut self, frame: &ServerFrame) {
        let line = serde_json::to_vec(frame).unwrap();
        lines::write_line(&mut self.writer, line, MAX_SERVER_FRAME).unwrap();
    }

    fn welcome(&mut self) {
        assert_eq!(
            self.read(),
            ClientFrame::Hello(Hello {
                protocol: PROTOCOL,
                release: "1.9.0".into()
            })
        );
        self.send(&ServerFrame::Welcome(Welcome {
            protocol: PROTOCOL,
            release: "1.9.1".into(),
            daemon: DAEMON_VERSION,
        }));
    }
}

/// Runs `call` on a thread of its own, as the client blocks until it's answered.
fn calling<T: Send + 'static>(
    client: &Arc<Client>,
    call: impl FnOnce(&Client) -> T + Send + 'static,
) -> std::thread::JoinHandle<T> {
    let client = Arc::clone(client);
    std::thread::spawn(move || call(&client))
}

/// A service of another protocol says which side is behind and hangs up, and the client hears
/// what it said: lifting the hello's timeout on a connection the service already left is an
/// I/O error on a Mac, which stood in its place.
#[test]
fn a_service_ahead_says_which_side_needs_which_release_and_hangs_up() {
    let (fake, client) = Fake::new();
    let welcome = calling(&client, Client::welcome);
    let mut service = fake.next();
    service.read();
    let behind = Behind {
        side: Side::Client,
        needs: "2.0.0".into(),
    };
    service.send(&ServerFrame::Behind {
        protocol: PROTOCOL + 1,
        release: "2.0.0".into(),
        behind: behind.clone(),
    });
    drop(service);
    match welcome.join().unwrap() {
        Err(ClientError::Behind(told)) => assert_eq!(told, behind),
        other => panic!("not told who is behind: {other:?}"),
    }
}

#[test]
fn answers_reach_their_callers_and_events_their_subscribers_until_the_service_hangs_up() {
    let (fake, client) = Fake::new();
    let notices = client.subscribe();
    let first = calling(&client, Client::follow_projects);
    let mut service = fake.next();
    service.welcome();
    let ClientFrame::Call { id, request } = service.read() else {
        panic!("not a call");
    };
    assert_eq!(request, Request::FollowProjects);
    let site = Project {
        path: "/src/site".into(),
        key: Key::Remote {
            remote: "github.com/owner/site".into(),
        },
        name: "site".into(),
    };
    service.send(&ServerFrame::Projects(Projects {
        projects: vec![site.clone()],
    }));
    let followed = Followed {
        project: "/src/app".into(),
        worktrees: vec![Worktree {
            id: WorktreeId("1111".into()),
            path: "/src/app".into(),
            head: Head::Branch("main".into()),
            main: true,
            moves: 0,
            moving: None,
            container: None,
        }],
        user: None,
    };
    service.send(&ServerFrame::Worktrees(followed.clone()));
    service.send(&ServerFrame::answer(
        id,
        Ok(
            json!({"projects": [{"path": "/src/app", "key": {"kind": "minted", "id": "2222"},
            "name": "app"}]}),
        ),
    ));
    let projects = first.join().unwrap().unwrap();
    assert_eq!(projects[0].name, "app");
    assert_eq!(
        notices.recv_timeout(WAIT).unwrap(),
        Notice::Projects(vec![site])
    );
    assert_eq!(
        notices.recv_timeout(WAIT).unwrap(),
        Notice::Worktrees(followed)
    );
    drop(service);
    assert_eq!(notices.recv_timeout(WAIT).unwrap(), Notice::Disconnected);

    let again = calling(&client, Client::facts);
    let mut service = fake.next();
    service.welcome();
    let ClientFrame::Call { request, .. } = service.read() else {
        panic!("not a call");
    };
    assert_eq!(request, Request::HostFacts);
    drop(service);
    assert!(matches!(again.join().unwrap(), Err(ClientError::Closed)));
}
