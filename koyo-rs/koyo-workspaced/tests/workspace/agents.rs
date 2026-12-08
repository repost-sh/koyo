//! A stand-in for the host's agent host, listening where the service is told it does: it
//! welcomes every client in its protocol, has no chats at work, so a move's hold of a worktree's
//! chats is taken at once, and none to hand over or forget. It runs no agent.

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::path::Path;

use koyo_agent_wire::protocol::wire::{HOST_VERSION, PROTOCOL};
use serde_json::{Value, json};

/// The stand-in, which listens until the test's process ends.
pub struct StandIn;

impl StandIn {
    /// A stand-in listening at `socket`.
    pub fn start(socket: &Path) -> StandIn {
        let listener = koyo_daemon::bind(socket).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                std::thread::spawn(move || serve(stream));
            }
        });
        StandIn
    }
}

/// Answers one client until it hangs up.
fn serve(mut stream: UnixStream) {
    let reader = BufReader::new(stream.try_clone().unwrap());
    for line in reader.lines() {
        let Ok(line) = line else { return };
        let request: Value = serde_json::from_str(&line).unwrap();
        let result = match request["method"].as_str().unwrap() {
            "hello" => json!({
                "protocol": PROTOCOL,
                "release": "1.0.0",
                "version": HOST_VERSION,
                "pid": std::process::id(),
                "busy": false,
            }),
            "move.hold" => json!({"held": true}),
            "move.handOver" => json!({"piece": null}),
            "move.chats" => json!({"chats": []}),
            "move.release" | "move.forget" => json!({}),
            other => panic!("the stand-in wasn't asked for {other}"),
        };
        let mut answer = json!({"id": request["id"], "result": result}).to_string();
        answer.push('\n');
        if stream.write_all(answer.as_bytes()).is_err() {
            return;
        }
    }
}
