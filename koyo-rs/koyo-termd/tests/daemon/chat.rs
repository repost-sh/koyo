//! The chat a terminal runs (`docs/chat.md`): the app stamps it at `Open`, and the daemon
//! keeps it for as long as it keeps the terminal.

use std::collections::{BTreeMap, BTreeSet};

use koyo_term_control::{
    CliChat, ClientKind, IfExists, OpenRequest, RequestBody, ResponseBody, Size, Status,
};

use super::{StopOnDrop, connect, test_dir, wait_until};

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
        worktree: None,
        name: "chat-0b5e6f0a".into(),
        command: vec!["/bin/sh".into(), "-c".into(), "sleep 30".into()],
        cwd: Some(cwd.clone()),
        env: BTreeMap::new(),
        size: Some(Size::cells(60, 12)),
        labels: BTreeSet::new(),
        if_exists: IfExists::Attach,
        respawn: true,
        chat: Some(chat.clone()),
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
