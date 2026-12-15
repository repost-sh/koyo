//! A stand-in for the host's agent host, listening where the service is told it does
//! (`koyo_chat_api::stand_in`): it has no chats at work, so a move's hold of a worktree's chats is
//! taken at once, and none to hand over or forget. It runs no agent.

use std::path::Path;

use koyo_chat_api::stand_in::{Call, Reply, StandIn};
use serde_json::json;

/// A stand-in listening at `socket`, until it's dropped.
pub fn start(socket: &Path) -> StandIn {
    let listener = koyo_daemon::bind(socket).unwrap();
    StandIn::serve(listener, answer).unwrap()
}

fn answer(call: &Call) -> Reply {
    let result = match call.method {
        "HoldFolder" => json!({"held": true}),
        "HandOver" => json!({"piece": null}),
        "ListMoveChats" => json!({"chats": []}),
        "ReleaseHold" | "ForgetChats" => json!({}),
        other => panic!("the stand-in wasn't asked for {other}"),
    };
    Reply::of(result)
}
