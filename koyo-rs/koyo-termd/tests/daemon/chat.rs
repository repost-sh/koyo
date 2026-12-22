//! The chat a terminal runs: the app names it at `Open`, the daemon builds
//! the command that runs it from its own `koyo`, data folder and the chat's folder, keeps it
//! for as long as it keeps the terminal, and finds the terminal by it.

use std::collections::BTreeMap;

use koyo_term_control::{
    Account, CliChat, ClientKind, CloseAfterExit, OpenRequest, Place, Program, Selector, Size,
    Status,
};

use super::{DAEMON, StopOnDrop, connect, test_dir, wait_until};

/// A chat's terminal is stamped with its chat, which it keeps across the daemon's restart, and
/// an open of the chat after finds that terminal and runs it again.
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
        place: Place::Worktree {
            selector: Selector::Current,
            cwd: Some(cwd.clone()),
        },
        program: Some(Program::Chat(chat.clone())),
        env: BTreeMap::new(),
        account: Account::InUse,
        size: Some(Size::cells(60, 12)),
        close_after_exit: CloseAfterExit::Never,
    };
    let app = connect(&dir, ClientKind::App);
    let terminal = app.opened(&request);
    assert_eq!(terminal.chat.as_ref(), Some(&chat));
    assert_eq!(terminal.display_title(), "claude", "its provider, no title set");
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
    let shell = app.open(&cwd, &["/bin/sh", "-c", "sleep 30"]);
    assert_eq!(shell.chat, None);
    let stamps = |listed: Vec<koyo_term_control::TerminalSummary>| -> Vec<Option<CliChat>> {
        let mut records: Vec<_> = listed.into_iter().map(|summary| summary.record).collect();
        records.sort_by_key(|record| record.chat.is_none());
        records.into_iter().map(|record| record.chat).collect()
    };
    assert_eq!(stamps(app.list()), [Some(chat.clone()), None]);

    app.connection.shutdown().unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
    let again = connect(&dir, ClientKind::App);
    let listed = again.list();
    assert!(
        listed
            .iter()
            .all(|summary| summary.record.status == Status::Exited)
    );
    assert_eq!(stamps(listed), [Some(chat.clone()), None]);

    let found = again.opened(&request);
    assert_eq!(found.handle, terminal.handle);
    assert_eq!(found.incarnation, 2);
    let terminal = found;
    assert_eq!(terminal.chat, Some(chat));
    again.connection.shutdown().unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
}
