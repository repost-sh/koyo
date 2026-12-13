//! A host's agent host, the compiled one on its fake provider, and a client of it, as the window
//! is: a chat made in a worktree, a message said in it, and its threads watched as they change.
//! And a stand-in in front of one, which passes every line on to it and back but holds a
//! hand-over's take-in until the test lets it go on: what a cut during the hand-over is made in.

use std::io::{self, BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

use crossbeam_channel::Receiver as Heard;
use koyo_agent::client::{Client, ClientError, Heard as Said};
use koyo_agent::protocol::events::Event;
use koyo_agent::protocol::ids::{MessageId, ThreadId};
use koyo_agent::protocol::methods::{
    ClientKind, CreateParams, Delivery, Empty, HelloParams, OpenParams, SendParams, Sent,
    StopParams, ThreadSnapshot, ThreadsCreate, ThreadsOpen, ThreadsWatch, TurnsSend, TurnsStop,
};
use koyo_agent::protocol::model::{Prompt, ThreadSummary};
use koyo_daemon::DaemonDir;

use crate::{Host, PROGRAM, RELEASE, WAIT};

/// The agent host `script/agent-host` builds, which `script/check` runs before the tests.
pub fn program() -> PathBuf {
    let host =
        Path::new(env!("KOYO_CHECKOUT")).join("koyo-js/koyo-agent-host/dist/koyo-agent-host");
    assert!(
        host.is_file(),
        "{} isn't there: run script/agent-host first",
        host.display()
    );
    host
}

impl Host {
    /// Starts the host's agent host on its fake provider, listening where [`Host::agents`]
    /// says.
    pub(crate) fn start_agents(&self) {
        let mut command =
            koyo_agent::client::host_command(&program(), Path::new(PROGRAM), &[], &self.agents);
        command.env("KOYO_AGENT_PROVIDER", "fake");
        self.run(&self.agents, command);
    }

    /// Stops the host's agent host and starts it again, as a host started again starts it.
    pub(crate) fn restart_agents(&self) {
        koyo_daemon::stop(&self.agents, |_| false).unwrap();
        self.start_agents();
    }

    /// A client of the host's agent host, watching its threads.
    pub(crate) fn chats(&self) -> Chats {
        let stream = koyo_daemon::connect(&self.agents.socket()).unwrap();
        let hello = HelloParams::new(ClientKind::Test, RELEASE);
        let connected = Client::over(stream, &hello).unwrap().agreed().unwrap();
        let chats = Chats {
            client: connected.client,
            heard: connected.events,
        };
        chats.threads();
        chats
    }

    /// The folders whose chats a move holds on its agent host, as the host tells a client that
    /// starts watching its threads.
    pub(crate) fn held_folders(&self) -> Vec<String> {
        let chats = self.chats();
        (chats.heard.try_iter())
            .filter_map(|said| match said {
                Said::Event(event) => match *event {
                    Event::FolderHeld(folder) if folder.held => Some(folder.cwd),
                    _ => None,
                },
                Said::Answered(_) => None,
            })
            .collect()
    }
}

/// A client of an agent host, which watches its threads.
pub(crate) struct Chats {
    client: Client,
    heard: Heard<Said>,
}

impl Chats {
    /// The host's threads, as lists show them now.
    pub(crate) fn threads(&self) -> Vec<ThreadSummary> {
        self.client.request::<ThreadsWatch>(&Empty {}).unwrap()
    }

    /// The thread `id` as lists show it now, if the host has it.
    pub(crate) fn thread(&self, id: &ThreadId) -> Option<ThreadSummary> {
        self.threads().into_iter().find(|thread| thread.id == *id)
    }

    /// A new chat in the folder `cwd`, on the fake provider.
    pub(crate) fn create(&self, cwd: &Path) -> ThreadId {
        let params = CreateParams {
            cwd: cwd.display().to_string(),
            provider: Some("fake".into()),
            model: None,
            effort: None,
            fast: false,
            permission: None,
            plan: false,
            brief: None,
        };
        self.client.request::<ThreadsCreate>(&params).unwrap().id
    }

    /// Says `text` in the chat `id`, starting a turn.
    pub(crate) fn say(&self, id: &ThreadId, text: &str) -> Result<Sent, ClientError> {
        let params = SendParams {
            thread_id: id.clone(),
            prompt: Prompt {
                message_id: MessageId::fresh(),
                text: text.to_owned(),
                attachments: Vec::new(),
            },
            delivery: Delivery::Auto,
        };
        self.client.request::<TurnsSend>(&params)
    }

    /// Stops the turn of the chat `id`.
    pub(crate) fn stop(&self, id: &ThreadId) {
        let params = StopParams {
            thread_id: id.clone(),
            force: false,
        };
        self.client.request::<TurnsStop>(&params).unwrap();
    }

    /// Ends the turn of the chat `id` at once, its process ended, as a stop the person forces
    /// does.
    pub(crate) fn stop_now(&self, id: &ThreadId) {
        let params = StopParams {
            thread_id: id.clone(),
            force: true,
        };
        self.client.request::<TurnsStop>(&params).unwrap();
    }

    /// The chat `id` with its rows, as the window opens it.
    pub(crate) fn open(&self, id: &ThreadId) -> ThreadSnapshot {
        let params = OpenParams {
            thread_id: id.clone(),
            since_seq: None,
        };
        self.client.request::<ThreadsOpen>(&params).unwrap()
    }

    /// Waits until the chat `id` is as `wanted` says, as lists show it, the changes before
    /// skipped. Fails when it isn't within [`WAIT`].
    pub(crate) fn until(&self, id: &ThreadId, wanted: impl Fn(&ThreadSummary) -> bool) {
        if self.thread(id).is_some_and(|thread| wanted(&thread)) {
            return;
        }
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.heard.recv_timeout(left) {
                Ok(Said::Event(event)) => {
                    if let Event::ThreadSummary(thread) = *event
                        && thread.id == *id
                        && wanted(&thread)
                    {
                        return;
                    }
                }
                Ok(Said::Answered(_)) => {}
                Err(error) => panic!("the chat never came to it, {error}: {:?}", self.thread(id)),
            }
        }
    }
}

/// A stand-in in front of an agent host, holding the take-in it was told to: it says so on
/// `asked`, and ends that connection when it's cut.
pub(crate) struct Between {
    pub(crate) asked: Receiver<()>,
    held: Sender<()>,
}

impl Between {
    /// A stand-in listening where `at` says, in front of the agent host in `behind`, holding
    /// the `nth` take-in of a hand-over it's asked for.
    pub(crate) fn start(at: &DaemonDir, behind: &DaemonDir, nth: usize) -> Between {
        std::fs::create_dir_all(at.root()).unwrap();
        let listener = koyo_daemon::bind(&at.socket()).unwrap();
        let (asked, heard) = std::sync::mpsc::channel();
        let (go, waiting) = std::sync::mpsc::channel();
        let held = Arc::new(Hold {
            nth,
            seen: AtomicUsize::new(0),
            asked,
            go: std::sync::Mutex::new(waiting),
        });
        let behind = behind.socket();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let (held, behind) = (Arc::clone(&held), behind.clone());
                std::thread::spawn(move || pass(stream, &behind, &held));
            }
        });
        Between {
            asked: heard,
            held: go,
        }
    }

    /// Ends the connection whose take-in it holds, as a cut between the hosts would.
    pub(crate) fn cut(self) {
        drop(self.held);
    }
}

/// Which take-in the stand-in holds, how many it's seen, and the test's two ends.
struct Hold {
    nth: usize,
    seen: AtomicUsize,
    asked: Sender<()>,
    go: std::sync::Mutex<Receiver<()>>,
}

/// Passes the lines of `client` on to the agent host at `behind`, and everything it says back,
/// until either ends; the take-in `held` says is held.
fn pass(client: UnixStream, behind: &Path, held: &Hold) {
    let Ok(mut host) = koyo_daemon::connect(behind) else {
        return;
    };
    let (Ok(mut back), Ok(mut answers)) = (client.try_clone(), host.try_clone()) else {
        return;
    };
    std::thread::spawn(move || io::copy(&mut answers, &mut back));
    for line in BufReader::new(client).lines() {
        let Ok(line) = line else { break };
        if line.contains(r#""method":"move.takeIn""#)
            && held.seen.fetch_add(1, Ordering::SeqCst) + 1 == held.nth
        {
            let _ = held.asked.send(());
            if held.go.lock().unwrap().recv().is_err() {
                break;
            }
        }
        if host.write_all(format!("{line}\n").as_bytes()).is_err() {
            break;
        }
    }
    let _ = host.shutdown(std::net::Shutdown::Both);
}
