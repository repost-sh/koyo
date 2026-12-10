//! The pool's Claude account in use reaches the programs (`docs/hosts.md` 5.2, Tokens): a
//! terminal is given what the gateway of its data folder decided, the account in use's token or
//! nothing; a terminal started after it changed has the new one, and one started before keeps
//! what it had. One opened with the account withheld is given none of it, as the one that runs
//! `claude setup-token` for Add Account is, and once it's closed its daemon keeps nothing of what
//! it printed. On a host, a terminal runs Koyo's copy of a harness in the copy's own folders, as
//! the host's file says, the gateway down and no token given too.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use koyo_daemon::harnesses::{Copies, Harness};
use koyo_gateway_control::as_host::AsHost;
use koyo_gateway_control::start::StartEnvironment;
use koyo_gateway_control::{DeviceId, GatewayDir};
use koyo_term_control::{
    Account, ClientKind, EventKind, Naming, OpenRequest, Place, Program, RequestBody, Size,
};

use super::{DAEMON, StopOnDrop, connect, test_dir, wait_until};

/// A stand-in for `claude setup-token`: what the CLI prints once the person signed in, after
/// its warning when the environment gives it a login already.
const SETUP_TOKEN: &str = r#"[ -n "$CLAUDE_CODE_OAUTH_TOKEN" ] &&
  echo "You already have authentication configured via environment variable"
echo "Long-lived authentication token created"
echo "Your OAuth token (valid for 1 year):"
echo "sk-ant-oat01-dee-printed"
echo "Store this token securely. You won't be able to see it again."
echo "Use this token by setting: export CLAUDE_CODE_OAUTH_TOKEN=<token>""#;

/// The gateway of `data` gives a program started now `token`, or nothing.
fn given(data: &Path, token: Option<&str>) {
    let gateway = GatewayDir::in_data(data);
    std::fs::create_dir_all(gateway.root()).unwrap();
    let given = token.map(|token| ("ana@example.com", token));
    StartEnvironment::new(given).save(&gateway).unwrap();
}

/// A program at `path` that runs `script`.
fn program(path: &Path, script: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_terminal_on_a_host_whose_gateway_is_down_runs_koyos_copy_in_its_folders_with_no_token() {
    let dir = test_dir("accounts-host");
    let _stop = StopOnDrop(dir.clone());
    std::fs::create_dir_all(dir.root()).unwrap();
    let data = dir.root().parent().unwrap().to_path_buf();
    let home = data.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let profile = "PATH=\"$HOME/bin:$PATH\"\nexport PATH\n";
    std::fs::write(home.join(".profile"), profile).unwrap();
    let ran = data.join("ran");
    program(&home.join("bin/claude"), &format!("echo person > '{}'", ran.display()));
    let copies = Copies::in_data(&data);
    let said = r#"printf 'copy\n%s\n[%s]\n' "$CLAUDE_CONFIG_DIR" "$CLAUDE_CODE_OAUTH_TOKEN""#;
    let copy = copies.program(Harness::Claude).unwrap();
    program(&copy, &format!("{said} > '{}'", ran.display()));
    let gateway = GatewayDir::in_data(&data);
    std::fs::create_dir_all(gateway.root()).unwrap();
    let host = AsHost {
        main: DeviceId::from_bytes([7; 32]),
        given: copies.given(),
    };
    AsHost::save(&gateway, Some(&host)).unwrap();
    let mut daemon = Command::new(DAEMON);
    daemon.env("HOME", &home).env("SHELL", "/bin/sh").env("PATH", "/usr/bin:/bin");
    daemon.env_remove("CLAUDE_CODE_OAUTH_TOKEN");
    koyo_daemon::start(&dir.daemon(), daemon).unwrap();
    let client = connect(&dir, ClientKind::App);

    client.open("claude", &data, &["/bin/sh", "-c", "claude; sleep 30"], false);
    wait_until("a claude ran", || {
        std::fs::read_to_string(&ran).is_ok_and(|said| said.ends_with('\n'))
    });
    let folder = copies.root().join(".claude");
    let expected = format!("copy\n{}\n[]\n", folder.display());
    assert_eq!(std::fs::read_to_string(&ran).unwrap(), expected);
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

/// Whether no file under `folder` holds `secret`.
fn nowhere_under(folder: &Path, secret: &[u8]) -> bool {
    std::fs::read_dir(folder).unwrap().all(|entry| {
        let path = entry.unwrap().path();
        if path.is_dir() {
            return nowhere_under(&path, secret);
        }
        let bytes = std::fs::read(&path).unwrap_or_default();
        !bytes.windows(secret.len()).any(|window| window == secret)
    })
}

#[test]
fn a_terminal_withholding_the_account_runs_setup_token_on_its_own_login_and_leaves_nothing() {
    let dir = test_dir("accounts-withheld");
    let _stop = StopOnDrop(dir.clone());
    std::fs::create_dir_all(dir.root()).unwrap();
    let data = dir.root().parent().unwrap().to_path_buf();
    let home = data.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(".profile"), "PATH=\"$HOME/bin:$PATH\"\nexport PATH\n").unwrap();
    program(&home.join("bin/claude"), SETUP_TOKEN);
    given(&data, Some("sk-ant-oat01-ana"));
    let mut daemon = Command::new(DAEMON);
    daemon.env("HOME", &home).env("SHELL", "/bin/sh");
    daemon.env_remove("CLAUDE_CODE_OAUTH_TOKEN");
    koyo_daemon::start(&dir.daemon(), daemon).unwrap();
    let client = connect(&dir, ClientKind::App);

    let program = Program::Line("claude setup-token".to_owned());
    let request = OpenRequest {
        account: Account::Withheld,
        size: Some(Size::cells(100, 24)),
        ..OpenRequest::new(Place::NoWorktree { cwd: home }, Naming::After("claude".into()), program)
    };
    let handle = client.opened(request).0.handle;
    client.event_until(&handle, |kind| matches!(kind, EventKind::Exited { .. }));
    let printed = client.screen(&handle).lines.join("\n");
    assert!(printed.contains("Use this token by setting"), "{printed}");
    assert!(!printed.contains("You already have authentication"), "given a login: {printed}");
    let folder = dir.terminal(&handle);
    assert!(folder.exists(), "what it printed kept while it's open");

    let close = RequestBody::Close {
        handle: handle.clone(),
        force: true,
    };
    client.connection.request(close).unwrap();
    client.event_until(&handle, |kind| matches!(kind, EventKind::Closed));
    let left: Vec<_> = (std::fs::read_dir(&folder).into_iter().flatten())
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(!folder.exists(), "its folder outlived it, with {left:?}");
    assert!(nowhere_under(dir.root(), b"sk-ant-oat01-dee-printed"), "the token kept on disk");
}
