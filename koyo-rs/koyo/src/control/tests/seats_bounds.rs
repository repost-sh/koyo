//! What a held seat may keep open, each past its bound refused in its words and made again once
//! one goes; and the topics a held follower hears, its own worktree's alone.

use std::sync::{Arc, Mutex};

use gpui_kit::TestAppContext;
use koyo_app_control::{ErrorCode, Scope, Topic};
use koyo_gateway_control::DeviceId;
use koyo_term_control::{Event, EventKind, HELD_TERMINALS, Handle, Status, TerminalRecord};
use serde_json::{Value, json};

use super::host::{member_host, until_answered};
use super::seats::{OWN, WEB, seated, seated_on};
use super::{
    Request, allow, call, controlled, external, held, op, read_shell, send, slot, taken, terminal,
};
use crate::control::handle;
use crate::control::topics::BATCH;
use crate::hosts::{self, Host, Hosts};
use crate::place::{HostId, Seat};
use crate::test_support::{repo, scratch, terminal_record};
use crate::workspace_service::stand_in::until;

/// A seat's terminals opened by tab are its worktree's in its host's daemon, opened as held,
/// which the daemon counts with what the seat's held callers open there until each is closed:
/// closing their tabs, which leaves them running, frees no room; the daemon closing one does.
/// The person's own terminals there aren't counted.
#[gpui_kit::test]
fn a_seat_keeps_so_many_terminals_open_by_tab_until_its_hosts_daemon_closes_one(
    cx: &mut TestAppContext,
) {
    let seated = seated("seat-terminals", cx);
    let open = json!({ "kind": "terminal" });
    let panes: Vec<Value> = (0..HELD_TERMINALS)
        .map(|_| call(&seated.caller, "tab_open", open.clone(), cx).unwrap()["pane"].clone())
        .collect();
    let opening = |pane: &Value, cx: &mut TestAppContext| {
        read_shell(&seated.rig, cx, |shell, _| {
            let id = pane.as_u64().unwrap();
            let ((project, branch, _), _) = shell.workspace.find_pane(|found| found.id == id).unwrap();
            let unit = &shell.workspace.projects[project].branches[branch];
            let terminal = unit.pane(id).and_then(crate::model::Pane::terminal).unwrap();
            shell.terminals.asked_open(terminal).map(|request| request.held)
        })
    };
    let held: Vec<Option<bool>> = panes.iter().map(|pane| opening(pane, cx)).collect();
    let member = seated.member;
    let handles: Vec<String> = (0..HELD_TERMINALS).map(|n| format!("term_seat_{n}")).collect();
    seated.rig.shell.update(cx, |shell, _| {
        for handle in &handles {
            let record = TerminalRecord {
                held: true,
                ..terminal_record(handle, WEB, Status::Idle, "prompt")
            };
            let opened = EventKind::Opened { terminal: Box::new(record) };
            shell.terminals.heard_on(member, &Event { handle: Handle(handle.clone()), kind: opened });
        }
    });
    for pane in &panes {
        call(&seated.caller, "tab_close", json!({ "pane": pane }), cx).unwrap();
    }
    let past = call(&seated.caller, "tab_open", open.clone(), cx).expect_err("past the bound");
    assert_eq!(past.code, ErrorCode::ScopeDenied);
    assert_eq!(
        past.message,
        format!(
            "A chat on a server keeps at most {HELD_TERMINALS} terminals open in its worktree; close one first."
        )
    );
    assert!(held.iter().all(|held| *held == Some(true)), "each opened as held");
    let person = terminal("term_1");
    let persons = call(&person, "tab_open", json!({ "kind": "terminal", "worktree": "koyo/web" }), cx);
    let persons = persons.unwrap()["pane"].clone();
    assert_eq!(opening(&persons, cx), Some(false), "the person's isn't held");
    let split = json!({ "pane": persons, "kind": "terminal", "edge": "right" });
    assert_eq!(call(&seated.caller, "pane_split", split, cx).unwrap_err().code, ErrorCode::ScopeDenied);
    seated.rig.shell.update(cx, |shell, _| {
        let closed = Event { handle: Handle(handles[0].clone()), kind: EventKind::Closed };
        shell.terminals.heard_on(member, &closed);
    });
    call(&seated.caller, "tab_open", open, cx).unwrap();
}

#[gpui_kit::test]
fn a_seat_makes_so_many_worktrees_and_one_more_once_one_is_removed(cx: &mut TestAppContext) {
    let root = repo("seat-made", &[("README.md", "hi\n")]);
    let rig = controlled("seat-made", &[], cx);
    let key = DeviceId::from_bytes([8; 32]);
    let member = HostId::Member(key);
    let served = crate::workspace_service::stand_in::served_member(key, "seat-made");
    cx.update(|cx| hosts::set_members(cx, vec![served]));
    let service = cx.read(|cx| Hosts::global(cx).get(&member).and_then(Host::workspace).cloned());
    let service = service.unwrap();
    service.set_worktrees_dir(Some(&scratch("seat-made-worktrees"))).unwrap();
    service.add_project(&root).unwrap();
    let listed = |cx: &mut TestAppContext| {
        read_shell(&rig, cx, |shell, _| {
            let units = shell.workspace.projects.iter().flat_map(|project| &project.branches);
            units.filter(|unit| unit.host == member).count()
        })
    };
    until(cx, "the member lists its project", |cx| listed(cx) == 1);
    let seat = Seat {
        host: member,
        path: root,
    };
    let caller = held(&seat, OWN, cx);
    let branches = call(&caller, "worktree_branches", json!({}), cx).unwrap();
    assert_eq!(branches["defaultBase"], json!("main"), "its project's part on its host");
    let bound = 4;
    for made in 0..bound {
        let name = format!("made-{made}");
        let asked = json!({ "name": name, "select": false });
        call(&caller, "worktree_create", asked, cx).unwrap();
        until(cx, "the member lists it", |cx| listed(cx) == made + 2);
    }
    let past = call(&caller, "worktree_create", json!({ "name": "made-4", "select": false }), cx);
    let past = past.expect_err("past the bound");
    assert_eq!(past.code, ErrorCode::ScopeDenied);
    assert_eq!(
        past.message,
        format!("A chat on a server makes at most {bound} worktrees; the person can remove one.")
    );
    allow("Deleter", &Scope::ALL, cx);
    let deleting = send(&external("Deleter"), None, op("worktree_delete", json!({ "worktree": "made-0" })), cx);
    until(cx, "the person is asked", |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Delete");
    until(cx, "deleted", |_| deleting.lock().unwrap().is_some());
    until(cx, "the member lists it no more", |cx| listed(cx) == bound);
    call(&caller, "worktree_create", json!({ "name": "made-5", "select": false }), cx).unwrap();
}

#[gpui_kit::test]
fn a_seat_makes_so_many_chats_and_one_more_once_one_goes(cx: &mut TestAppContext) {
    let mut heard = None;
    let seated = seated_on(
        "seat-chats",
        |key| {
            let (member, hearing) = member_host(key, &scratch("seat-chats-host"));
            heard = Some(hearing);
            member
        },
        cx,
    );
    let heard = heard.unwrap();
    let chats = read_shell(&seated.rig, cx, |shell, _| shell.chat_tabs.of(&seated.member).unwrap().clone());
    chats.update(cx, crate::chat::Chats::connect);
    let bound = 8;
    let make = |cx: &mut TestAppContext| {
        let asked = op("chat_create", json!({ "text": "hi", "select": false }));
        send(&seated.caller, None, asked, cx)
    };
    let asked: Vec<_> = (0..=bound).map(|_| make(cx)).collect();
    let answers: Vec<_> = asked.iter().map(|answered| until_answered(answered, cx)).collect();
    let chats_made: Vec<Value> = answers.iter().filter_map(|answer| answer.clone().ok()).collect();
    assert_eq!(chats_made.len(), bound, "asked at once, no more are made than the bound");
    let past = answers.into_iter().find_map(Result::err).expect("past the bound");
    assert_eq!(past.code, ErrorCode::ScopeDenied);
    assert_eq!(
        past.message,
        format!("A chat on a server keeps at most {bound} chats it made in its worktree; the person can delete one.")
    );
    assert_eq!(heard.of("threads.create").len(), bound);
    heard.remove(chats_made[0]["chat"].as_str().unwrap());
    until(cx, "the chat goes", |cx| {
        let id = koyo_agent::protocol::ids::ThreadId(chats_made[0]["chat"].as_str().unwrap().into());
        chats.read_with(cx, |chats, _| chats.summary(&id).is_none())
    });
    until_answered(&make(cx), cx).unwrap();
}

#[gpui_kit::test]
fn a_held_follower_hears_of_its_own_worktree_alone(cx: &mut TestAppContext) {
    let seated = seated("seat-topics", cx);
    let follow = |caller, connection, cx: &mut TestAppContext| {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let (subscribed, reply) = slot();
        let sink = Box::new({
            let heard = Arc::clone(&heard);
            move |topic| {
                heard.lock().unwrap().push(topic);
                true
            }
        });
        let request = Request::Subscribe {
            connection,
            caller,
            topics: vec![Topic::Workspace],
            sink,
            reply,
        };
        cx.update(|cx| handle(request, cx));
        assert!(taken(&subscribed).unwrap().is_ok());
        heard
    };
    let person = terminal("term_1");
    let whole = follow(person.clone(), 8, cx);
    let seat = follow(seated.caller.clone(), 9, cx);
    let mac = json!({ "kind": "launcher", "worktree": seated.mac });
    call(&person, "tab_open", mac, cx).unwrap();
    cx.executor().advance_clock(BATCH);
    cx.run_until_parked();
    assert_eq!(*whole.lock().unwrap(), [Topic::Workspace]);
    assert!(seat.lock().unwrap().is_empty(), "another worktree's tab is none of the seat's");
    call(&person, "tab_open", json!({ "kind": "launcher", "worktree": "koyo/web" }), cx).unwrap();
    cx.executor().advance_clock(BATCH);
    cx.run_until_parked();
    assert_eq!(*seat.lock().unwrap(), [Topic::Workspace], "its own worktree's tab is");
    assert_eq!(whole.lock().unwrap().len(), 2);
}
