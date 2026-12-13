//! The chat a terminal runs (`docs/chat.md`): the app names it at `Open`, the daemon builds
//! the command that runs it from its own `koyo`, data folder and the chat's folder, and keeps it
//! for as long as it keeps the terminal.

use std::collections::{BTreeMap, BTreeSet};

use koyo_term_control::{
    Account, CliChat, ClientKind, IfExists, Naming, OpenRequest, Place, Program, RequestBody,
    ResponseBody, Selector, Size, Status,
};

use super::{DAEMON, StopOnDrop, connect, test_dir, wait_until};

#[test]
fn a_chats_stamp_is_listed_and_survives_a_restart_and_a_respawn() {
    let dir = test_dir("chat-stamp");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let chat = CliChat {
        provider: "claude".into(),
        id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
    };
    let request = OpenRequest {
        held: false,
        place: Place::Worktree {
            selector: Selector::Current,
            cwd: Some(cwd.clone()),
        },
        name: Naming::Exactly("chat-0b5e6f0a".into()),
        program: Some(Program::Chat(chat.clone())),
        env: BTreeMap::new(),
        account: Account::InUse,
        size: Some(Size::cells(60, 12)),
        labels: BTreeSet::new(),
        if_exists: IfExists::Attach,
        respawn: true,
    };
    let app = connect(&dir, ClientKind::App);
    let opened = app
        .connection
        .request(RequestBody::Open(request.clone()))
        .unwrap();
    let ResponseBody::Opened { terminal, existed } = opened else {
        panic!("{opened:?}");
    };
    assert!(!existed);
    assert_eq!(terminal.chat.as_ref(), Some(&chat));
    let data = dir.data_dir().unwrap().to_string_lossy().into_owned();
    let folder = cwd.to_string_lossy().into_owned();
    assert_eq!(
        terminal.command,
        [
            DAEMON,
            "cli-chat",
            "run",
            "claude",
            &chat.id,
            "--data-dir",
            &data,
            "--cwd",
            &folder,
            "--incus",
            "/var/lib/incus/unix.socket",
            "--work",
            "/var/lib/koyo/work",
            "--home",
            "/home/koyo"
        ],
        "the daemon's own program, on its own data folder, of the chat's folder, its containers a \
         server's"
    );
    let (shell, _) = app.open("shell", &cwd, &["/bin/sh", "-c", "sleep 30"], false);
    assert_eq!(shell.chat, None);
    let stamps = |listed: Vec<koyo_term_control::TerminalSummary>| -> Vec<Option<CliChat>> {
        let mut records: Vec<_> = listed.into_iter().map(|summary| summary.record).collect();
        records.sort_by(|a, b| a.name.cmp(&b.name));
        records.into_iter().map(|record| record.chat).collect()
    };
    assert_eq!(stamps(app.list()), [Some(chat.clone()), None]);

    app.connection.request(RequestBody::Shutdown).unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
    let again = connect(&dir, ClientKind::App);
    let listed = again.list();
    assert!(
        listed
            .iter()
            .all(|summary| summary.record.status == Status::Exited)
    );
    assert_eq!(stamps(listed), [Some(chat.clone()), None]);

    let reopened = again
        .connection
        .request(RequestBody::Open(request))
        .unwrap();
    let ResponseBody::Opened { terminal, existed } = reopened else {
        panic!("{reopened:?}");
    };
    assert!(existed);
    assert_eq!(terminal.incarnation, 2);
    assert_eq!(terminal.chat, Some(chat));
    again.connection.request(RequestBody::Shutdown).unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
}
