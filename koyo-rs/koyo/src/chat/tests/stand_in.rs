//! A stand-in agent host for the chats' tests: it answers each request as the test says, after
//! the events the test has it send first, and remembers what it was asked, in order. It runs no
//! agent, and lists no chat unless the test says.

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use koyo_agent::agent_client::AgentClient;
use koyo_agent::client::Client;
use koyo_agent::own::OwnHost;
use koyo_agent::protocol::methods::{ClientKind, HelloParams};
use koyo_agent::protocol::model::ThreadSummary;
use koyo_agent::protocol::wire::{HOST_VERSION, PROTOCOL};
use koyo_daemon::DaemonDir;
use koyo_gateway_control::DeviceId;
use serde_json::{Value, json};

use crate::hosts::Member;
use crate::test_support::scratch;

/// What the stand-in sends for one request: the events first, then the result, or why it
/// refuses.
pub(in crate::chat) struct Reply {
    pub events: Vec<Value>,
    pub result: Result<Value, String>,
}

impl Reply {
    pub(in crate::chat) fn of(result: Value) -> Reply {
        Reply {
            events: Vec::new(),
            result: Ok(result),
        }
    }

    /// The request refused, for the reason `why`.
    pub(in crate::chat) fn refused(why: &str) -> Reply {
        Reply {
            events: Vec::new(),
            result: Err(why.to_owned()),
        }
    }
}

/// The host's event that tells of `summary`.
pub(in crate::chat) fn told(summary: &ThreadSummary) -> Value {
    json!({ "event": "thread.summary", "params": summary })
}

/// How the stand-in answers a request other than the hello.
type Answer = dyn Fn(&Value) -> Reply + Send + Sync;

/// A stand-in host listening in a scratch folder of its own.
pub(in crate::chat) struct StandIn {
    pub dir: DaemonDir,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl StandIn {
    /// A stand-in named for `name` that answers as `answer` says.
    pub(in crate::chat) fn start(
        name: &str,
        answer: impl Fn(&Value) -> Reply + Send + Sync + 'static,
    ) -> StandIn {
        let dir = DaemonDir::new(scratch(name), "host");
        let listener = koyo_daemon::bind(&dir.socket()).unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (hearing, answer): (_, Arc<Answer>) = (Arc::clone(&asked), Arc::new(answer));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let (hearing, answer) = (Arc::clone(&hearing), Arc::clone(&answer));
                std::thread::spawn(move || serve(stream, &hearing, &*answer));
            }
        });
        StandIn { dir, asked }
    }

    /// This machine's host as the stand-in plays it, which is never started.
    pub(in crate::chat) fn own(&self) -> OwnHost {
        let hello = HelloParams::new(ClientKind::App, env!("CARGO_PKG_VERSION"));
        let never = || Command::new("/nonexistent/koyo-agent-host");
        OwnHost::new(self.dir.clone(), hello, never).unwrap()
    }

    /// A client of the stand-in that only connects to it, as one of another machine's host.
    pub(in crate::chat) fn connecting(&self) -> Arc<AgentClient> {
        let socket = self.dir.socket();
        let hello = HelloParams::new(ClientKind::App, env!("CARGO_PKG_VERSION"));
        AgentClient::over(move || Client::over(koyo_daemon::connect(&socket)?, &hello)).unwrap()
    }

    /// The member `key`, called `name`, whose agent host the stand-in plays, as the gateway
    /// would reach it: its terminals can't be reached.
    pub(in crate::chat) fn member(&self, key: DeviceId, name: &str) -> Member {
        let socket = self.dir.socket();
        let hello = HelloParams::new(ClientKind::App, env!("CARGO_PKG_VERSION"));
        Member {
            chats: Box::new(move || Client::over(koyo_daemon::connect(&socket)?, &hello)),
            ..Member::unreachable(key, name)
        }
    }

    /// The method of every request but the hellos, in order.
    pub(in crate::chat) fn methods(&self) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        (asked.iter())
            .filter_map(|request| request["method"].as_str().map(str::to_owned))
            .filter(|method| method != "hello")
            .collect()
    }

    /// The params of every request of `method`, in order.
    pub(in crate::chat) fn of(&self, method: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        (asked.iter())
            .filter(|request| request["method"] == method)
            .map(|request| request["params"].clone())
            .collect()
    }
}

/// Answers one connection's requests until it ends.
fn serve(stream: UnixStream, asked: &Mutex<Vec<Value>>, answer: &Answer) {
    let mut writer = stream.try_clone().unwrap();
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        let request: Value = serde_json::from_str(&line).unwrap();
        asked.lock().unwrap().push(request.clone());
        let reply = match request["method"].as_str().unwrap_or_default() {
            "hello" => Reply::of(json!({
                "protocol": PROTOCOL, "release": env!("CARGO_PKG_VERSION"), "version": HOST_VERSION,
                "pid": 4242, "busy": false,
            })),
            "threads.watch" | "providers.status" => {
                let listed = answer(&request);
                if listed.result.as_ref().is_ok_and(Value::is_array) {
                    listed
                } else {
                    Reply::of(json!([]))
                }
            }
            _ => answer(&request),
        };
        for event in reply.events {
            if writeln!(writer, "{event}").is_err() {
                return;
            }
        }
        let line = match reply.result {
            Ok(result) => json!({ "id": request["id"], "result": result }),
            Err(why) => json!({
                "id": request["id"], "error": { "code": "internal", "message": why },
            }),
        };
        if writeln!(writer, "{line}").is_err() {
            return;
        }
    }
}

/// Runs the app until `done` says so, as what it waits on comes from threads of its own, failing
/// after a while.
pub(in crate::chat) fn until(
    cx: &mut TestAppContext,
    what: &str,
    done: impl Fn(&mut TestAppContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(cx) {
        assert!(Instant::now() < deadline, "gave up waiting: {what}");
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
        std::thread::park_timeout(Duration::from_millis(5));
    }
}
