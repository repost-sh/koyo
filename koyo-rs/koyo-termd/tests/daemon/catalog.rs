//! The operation catalog end to end, as an agent's MCP calls carry
//! it out: open, send with its wait and read, the screen and the stream, waits, logs, a
//! repeated request id, closing what it opened, and the person's control as the last word.

use std::path::Path;

use koyo_term_control::catalog::Scope;
use koyo_term_control::exec::{Done, Executor};
use koyo_term_control::{ClientKind, ErrorCode, ProtocolError};
use serde_json::{Value, json};

use super::{StopOnDrop, connect, connect_from, test_dir};

fn lines(read: &Value) -> Vec<&str> {
    (read["lines"].as_array().unwrap().iter())
        .filter_map(Value::as_str)
        .collect()
}

#[test]
fn an_agent_drives_a_shell_through_the_catalog() {
    let dir = test_dir("catalog");
    let _stop = StopOnDrop(dir.clone());
    let checkout = std::fs::canonicalize(env!("KOYO_CHECKOUT")).unwrap();
    let relay = connect_from(&dir, ClientKind::Relay, Some(checkout));
    let agent = Executor::new(relay.connection.clone(), relay.welcome.actor, &Scope::AGENT);
    let call = |name: &str, args: Value| -> Result<Done, ProtocolError> { agent.call(name, args) };
    let home = dir.root().parent().unwrap().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(".zshrc"), "PS1='%# '\n").unwrap();

    let opened = call(
        "terminal_open",
        json!({
            "command": ["/bin/zsh", "-i"],
            "cwd": home,
            "env": { "HOME": home, "ZDOTDIR": home },
        }),
    )
    .unwrap();
    let terminal = &opened.structured["terminal"];
    assert_eq!(terminal["controller"]["kind"], "agent", "{opened:?}");
    let handle = terminal["terminal"].as_str().unwrap();
    let on = |name: &str, mut args: Value| {
        args["terminal"] = json!(handle);
        call(name, args)
    };
    let waited = on("terminal_wait", json!({ "for": "prompt" })).unwrap();
    assert_eq!(waited.structured["met"], true, "{waited:?}");

    let sent = on(
        "terminal_send",
        json!({
            "text": "echo from-the-catalog",
            "enter": true,
            "then": { "wait": { "for": "prompt" }, "read": {} },
        }),
    )
    .unwrap();
    assert_eq!(sent.structured["submission"], "observed", "{sent:?}");
    assert_eq!(sent.structured["wait"]["met"], true);
    assert!(
        lines(&sent.structured["read"]).contains(&"from-the-catalog"),
        "{sent:?}"
    );

    let stream = on("terminal_read", json!({ "mode": "stream" })).unwrap();
    assert!(
        stream.structured["text"]
            .as_str()
            .unwrap()
            .contains("from-the-catalog")
    );
    let missing = on(
        "terminal_wait",
        json!({ "for": "text", "pattern": "nothing like this", "timeoutMs": 300 }),
    )
    .unwrap();
    assert_eq!(missing.structured["met"], false);

    on(
        "terminal_send",
        json!({ "text": "false", "enter": true, "then": { "wait": { "for": "prompt" } } }),
    )
    .unwrap();
    let commands = on("terminal_log", json!({ "kind": "commands" })).unwrap();
    let entries = commands.structured["entries"].as_array().unwrap();
    assert_eq!(entries[0]["command"], "echo from-the-catalog");
    let failed = on(
        "terminal_log",
        json!({ "kind": "commands", "failed": true }),
    )
    .unwrap();
    let failed = failed.structured["entries"].as_array().unwrap();
    assert_eq!((failed.len(), &failed[0]["command"]), (1, &json!("false")));

    let once = json!({ "text": "echo once", "enter": true, "requestId": "send-once" });
    let first = on("terminal_send", once.clone()).unwrap();
    assert_eq!(on("terminal_send", once).unwrap(), first);
    let reused = on(
        "terminal_send",
        json!({ "text": "x", "requestId": "send-once" }),
    );
    assert_eq!(reused.unwrap_err().code, ErrorCode::RequestConflict);
    on(
        "terminal_wait",
        json!({ "for": "text", "pattern": "^once$" }),
    )
    .unwrap();
    let screen = on("terminal_read", json!({})).unwrap();
    let onces = lines(&screen.structured)
        .iter()
        .filter(|line| **line == "once")
        .count();
    assert_eq!(onces, 1, "{screen:?}");

    let unknown = on("terminal_read", json!({ "bogus": 1 })).unwrap_err();
    assert_eq!(unknown.code, ErrorCode::InvalidArgument);
    let unnamed = call("terminal_read", json!({})).unwrap_err();
    assert_eq!(unnamed.code, ErrorCode::InvalidArgument, "which terminal is said, never guessed");
    let listed = call("terminal_list", json!({})).unwrap();
    assert_eq!(listed.structured["terminals"].as_array().unwrap().len(), 1);

    the_person_takes_it_back(&dir, &agent, handle);
}

/// The person's Take control takes the terminal: the agent is told to leave it alone.
fn the_person_takes_it_back(dir: &koyo_term_control::TermDir, agent: &Executor, handle: &str) {
    let call = |name: &str, args: Value| agent.call(name, args);
    let person = connect(dir, ClientKind::App);
    person.claim(&koyo_term_control::Handle(handle.to_owned())).unwrap();
    let refused = call("terminal_send", json!({ "terminal": handle, "keys": ["backspace"] }))
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::PersonHasControl);
    let closing = call("terminal_close", json!({ "terminal": handle })).unwrap_err();
    assert_eq!(closing.code, ErrorCode::PersonHasControl);
    let listed = call("terminal_list", json!({})).unwrap();
    assert_eq!(listed.structured["terminals"][0]["controller"]["kind"], "human", "{listed:?}");
}

/// An agent ends what it opened, running or not, whether its hold lapsed or another agent's
/// connection closes it; what the person opened only once its program ended.
#[test]
fn an_agent_closes_what_an_agent_opened_and_leaves_the_persons_running() {
    let dir = test_dir("closes");
    let _stop = StopOnDrop(dir.clone());
    let checkout = std::fs::canonicalize(env!("KOYO_CHECKOUT")).unwrap();
    let person = connect(&dir, ClientKind::App);
    let agent = || {
        let relay = connect_from(&dir, ClientKind::Relay, Some(checkout.clone()));
        Executor::new(relay.connection.clone(), relay.welcome.actor, &Scope::AGENT)
    };
    let first = agent();
    let opened = first
        .call("terminal_open", json!({ "command": ["/bin/sleep", "600"] }))
        .unwrap();
    let handle = opened.structured["terminal"]["terminal"].clone();
    drop(first);
    let next = agent();
    let closed = next
        .call("terminal_close", json!({ "terminal": handle }))
        .unwrap();
    assert_eq!(closed.structured["closed"], handle);

    let persons = person
        .open(&checkout, &["/bin/sh", "-c", "read line"])
        .handle;
    let close = || next.call("terminal_close", json!({ "terminal": persons }));
    let refused = close().unwrap_err();
    assert_eq!(
        (refused.code, refused.code.word()),
        (ErrorCode::ScopeDenied, "scope_denied")
    );
    assert!(person.record(&persons).pid.is_some(), "it runs on");
    person.enter(&persons);
    super::wait_until("its program to end", || person.record(&persons).pid.is_none());
    close().unwrap();
}

/// An agent's terminals are its worktree's: one in another checkout lists only that
/// checkout's.
#[test]
fn each_agent_sees_its_own_worktrees_terminals() {
    let dir = test_dir("scope");
    let _stop = StopOnDrop(dir.clone());
    let checkout = std::fs::canonicalize(env!("KOYO_CHECKOUT")).unwrap();
    let other = dir.root().parent().unwrap().join("other");
    std::fs::create_dir_all(other.join(".git")).unwrap();
    std::fs::write(other.join(".git/HEAD"), "ref: refs/heads/elsewhere\n").unwrap();
    let agent = |cwd: &Path| {
        let relay = connect_from(&dir, ClientKind::Relay, Some(cwd.to_path_buf()));
        Executor::new(relay.connection, relay.welcome.actor, &Scope::AGENT)
    };
    let (here, there) = (agent(&checkout), agent(&other));
    let sleeper = || json!({ "command": ["/bin/sleep", "60"] });
    let opened = |agent: &Executor| {
        let opened = agent.call("terminal_open", sleeper()).unwrap();
        opened.structured["terminal"]["terminal"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (mine, theirs) = (opened(&here), opened(&there));

    let handles = |agent: &Executor| -> Vec<String> {
        let listed = agent.call("terminal_list", json!({})).unwrap();
        (listed.structured["terminals"].as_array().unwrap().iter())
            .map(|terminal| terminal["terminal"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(handles(&here), [mine]);
    assert_eq!(handles(&there), [theirs]);
}
