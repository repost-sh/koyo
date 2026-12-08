//! The pool's Claude account in use reaches the programs (`docs/hosts.md` 5.2, Tokens): a
//! terminal is given what the gateway of its data folder decided, the account in use's token or
//! nothing; a terminal started after it changed has the new one, and one started before keeps
//! what it had.

use std::path::Path;
use std::process::Command;

use koyo_gateway_control::GatewayDir;
use koyo_gateway_control::start::StartEnvironment;
use koyo_term_control::ClientKind;

use super::{DAEMON, StopOnDrop, connect, test_dir, wait_until};

/// The gateway of `data` gives a program started now `token`, or nothing.
fn given(data: &Path, token: Option<&str>) {
    let gateway = GatewayDir::in_data(data);
    std::fs::create_dir_all(gateway.root()).unwrap();
    StartEnvironment::on_main(token, None).save(&gateway).unwrap();
}

#[test]
fn a_terminal_started_after_a_switch_has_the_new_token_and_one_before_keeps_its_own() {
    let dir = test_dir("accounts-token");
    let _stop = StopOnDrop(dir.clone());
    std::fs::create_dir_all(dir.root()).unwrap();
    let data = dir.root().parent().unwrap().to_path_buf();
    let home = data.join("home");
    std::fs::create_dir_all(&home).unwrap();
    given(&data, Some("sk-ant-oat01-ana"));
    let mut daemon = Command::new(DAEMON);
    daemon.env("HOME", &home).env("SHELL", "/bin/sh");
    daemon.env_remove("CLAUDE_CODE_OAUTH_TOKEN");
    koyo_daemon::start(&dir.daemon(), daemon).unwrap();
    let client = connect(&dir, ClientKind::App);
    let go = data.join("go");
    let script = format!(
        r#"echo "first=$CLAUDE_CODE_OAUTH_TOKEN"; while [ ! -f '{}' ]; do sleep 0.05; done; echo "still=$CLAUDE_CODE_OAUTH_TOKEN"; sleep 30"#,
        go.display()
    );
    let (before, _) = client.open("before", &data, &["/bin/sh", "-c", &script], false);
    let screen = |terminal| client.screen(terminal).lines.join("\n");
    wait_until("the first terminal's token", || {
        screen(&before.handle).contains("first=sk-ant-oat01-ana")
    });

    given(&data, Some("sk-ant-oat01-bob"));
    let said = r#"echo "after=$CLAUDE_CODE_OAUTH_TOKEN"; sleep 30"#;
    let (after, _) = client.open("after", &data, &["/bin/sh", "-c", said], false);
    wait_until("the second terminal's token", || {
        screen(&after.handle).contains("after=")
    });
    assert!(
        screen(&after.handle).contains("after=sk-ant-oat01-bob"),
        "{}",
        screen(&after.handle)
    );
    std::fs::write(&go, "").unwrap();
    wait_until("the first terminal again", || {
        screen(&before.handle).contains("still=")
    });
    let first = screen(&before.handle);
    assert!(first.contains("still=sk-ant-oat01-ana"), "{first}");

    given(&data, None);
    let said = r#"echo "own=[$CLAUDE_CODE_OAUTH_TOKEN]"; sleep 30"#;
    let (own, _) = client.open("own", &data, &["/bin/sh", "-c", said], false);
    wait_until("the third terminal's token", || {
        screen(&own.handle).contains("own=[")
    });
    assert!(
        screen(&own.handle).contains("own=[]"),
        "nothing given, the login serves: {}",
        screen(&own.handle)
    );
}
