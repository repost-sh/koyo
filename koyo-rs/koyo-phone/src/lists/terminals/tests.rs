use std::collections::{BTreeMap, BTreeSet};

use koyo_chat_api::activity::{Activity, Attention};
use koyo_chat_api::cli::{CliChatState, CliChatSummary};
use koyo_chat_api::ids::CliChatId;
use koyo_chat_api::model::Beside;
use koyo_term_api::{
    Account, Actor, CliChat, Control, Event, EventKind, Handle, NameFrom, Size, Status,
    TerminalRecord, TerminalSummary,
};

use super::{OnHost, lists_change};

fn terminal(handle: &str, chat: Option<&str>) -> TerminalSummary {
    let record = TerminalRecord {
        handle: Handle(handle.into()),
        worktree: None,
        name: handle.into(),
        title: None,
        cwd: "/work".into(),
        runs_in: "/work".into(),
        command: vec![],
        env: BTreeMap::new(),
        account: Account::InUse,
        size: Size::default(),
        labels: BTreeSet::new(),
        created_ms: 1,
        created_by: Actor::system(),
        incarnation: 1,
        pid: Some(42),
        exit: None,
        status: Status::Running,
        status_reason: "command running".into(),
        last_exit: None,
        progress: None,
        control: Control::default(),
        attached_clients: 0,
        last_output_ms: 1,
        pinned: None,
        chat: chat.map(|id| CliChat {
            provider: "claude".into(),
            id: id.into(),
        }),
        name_from: NameFrom::Given,
        lead: None,
    };
    TerminalSummary {
        record,
        preview: String::new(),
    }
}

fn status(handle: &str, status: Status, reason: &str) -> Event {
    Event {
        handle: Handle(handle.into()),
        kind: EventKind::Status {
            status,
            reason: reason.into(),
            progress: None,
        },
    }
}

/// What goes on in each terminal `on_host` lists.
fn going_on(on_host: &OnHost) -> Vec<Activity> {
    let listed = on_host.listed().expect("the terminals are followed");
    listed.into_iter().map(|terminal| terminal.activity).collect()
}

#[test]
fn a_terminal_that_waits_for_the_person_says_so_until_it_goes_on() {
    let mut on_host = OnHost {
        followed: Some(vec![terminal("shell", None)]),
        ..OnHost::default()
    };
    assert!(on_host.took_status(&status("shell", Status::NeedsInput, "bell")));
    assert_eq!(going_on(&on_host)[0].attention, Some(Attention::NeedsYou));
    assert!(!on_host.took_status(&status("shell", Status::NeedsInput, "bell")), "as it was");
    assert!(!on_host.took_status(&status("another", Status::NeedsInput, "bell")), "not listed");
    assert!(on_host.took_status(&status("shell", Status::Idle, "prompt")));
    assert_eq!(going_on(&on_host), [Activity::default()]);
}

#[test]
fn a_chats_terminal_says_what_its_cli_does_for_as_long_as_it_runs() {
    let mut on_host = OnHost {
        followed: Some(vec![terminal("cli", Some("c1"))]),
        ..OnHost::default()
    };
    on_host.took_status(&status("cli", Status::NeedsInput, "bell"));
    assert_eq!(going_on(&on_host), [Activity::default()], "the daemon can only guess");
    let beside = Beside {
        subagents: 2,
        tasks: 1,
    };
    let said = CliChatSummary {
        chat: CliChatId("c1".into()),
        provider: "claude".into(),
        state: CliChatState::NeedsYou,
        title: None,
        said: None,
        beside,
    };
    on_host.cli.insert("c1".into(), said);
    let activity = going_on(&on_host)[0];
    assert_eq!((activity.work.turn, activity.work.beside), (false, beside));
    assert_eq!(activity.attention, Some(Attention::NeedsYou));
    on_host.took_status(&status("cli", Status::Exited, "exited 0"));
    assert_eq!(going_on(&on_host), [Activity::default()]);
}

#[test]
fn title_events_do_not_list_the_terminals_again() {
    assert!(!lists_change(&EventKind::Title {
        title: "⠋ thinking".to_owned(),
    }));
    assert!(lists_change(&EventKind::Closed));
    assert!(lists_change(&EventKind::Renamed {
        name: "shell".to_owned(),
        title: None,
        labels: BTreeSet::new(),
    }));
}
