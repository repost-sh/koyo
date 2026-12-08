//! The pool's Claude account in use reaches the programs (`docs/hosts.md` 5.2, Tokens): a
//! terminal gets the account in use's token, as the gateway of its data folder keeps it, where
//! the machine's own Claude login is another account, and nothing where it's that one; a
//! terminal started after a switch has the new token, and one started before keeps what it had.
//! The daemon runs with a home of the test's own, signed in to Claude as another account.

use std::path::Path;
use std::process::Command;

use koyo_accounts::pool::{AccountKey, IN_USE_FILE, InUseFile};
use koyo_term_control::ClientKind;

use super::{DAEMON, StopOnDrop, connect, test_dir, wait_until};

/// The gateway of `data` keeps `email`'s account in use, with `token`.
fn in_use(data: &Path, email: &str, token: &str) {
    let gateway = data.join("gateway");
    std::fs::create_dir_all(&gateway).unwrap();
    let file = InUseFile {
        key: AccountKey {
            email: email.to_owned(),
            organization_uuid: "org-acme".to_owned(),
        },
        account_uuid: String::new(),
        token: Some(token.to_owned()),
    };
    let fresh = gateway.join("account.json.new");
    std::fs::write(&fresh, serde_json::to_vec(&file).unwrap()).unwrap();
    std::fs::rename(fresh, gateway.join(IN_USE_FILE)).unwrap();
}

/// `home`'s Claude login is `email`'s.
fn signed_in(home: &Path, email: &str) {
    std::fs::create_dir_all(home).unwrap();
    let config = serde_json::json!({"oauthAccount": {
        "emailAddress": email, "organizationUuid": "org-acme",
    }});
    std::fs::write(home.join(".claude.json"), config.to_string()).unwrap();
}

#[test]
fn a_terminal_started_after_a_switch_has_the_new_token_and_one_before_keeps_its_own() {
    let dir = test_dir("accounts-token");
    let _stop = StopOnDrop(dir.clone());
    std::fs::create_dir_all(dir.root()).unwrap();
    let data = dir.root().parent().unwrap().to_path_buf();
    let home = data.join("home");
    signed_in(&home, "cy@example.com");
    in_use(&data, "ana@example.com", "sk-ant-oat01-ana");
    let mut daemon = Command::new(DAEMON);
    daemon.env("HOME", &home).env("SHELL", "/bin/sh");
    daemon
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CLAUDE_CODE_OAUTH_TOKEN");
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

    in_use(&data, "bob@example.com", "sk-ant-oat01-bob");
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

    signed_in(&home, "bob@example.com");
    let said = r#"echo "own=[$CLAUDE_CODE_OAUTH_TOKEN]"; sleep 30"#;
    let (own, _) = client.open("own", &data, &["/bin/sh", "-c", said], false);
    wait_until("the third terminal's token", || {
        screen(&own.handle).contains("own=[")
    });
    assert!(
        screen(&own.handle).contains("own=[]"),
        "the login serves: {}",
        screen(&own.handle)
    );
}
