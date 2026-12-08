//! Moving a worktree as the window offers it (`docs/hosts.md` 4.6, 6.1, 6.2): the hosts **Move
//! to** lists and why one can't take it, what the sheet says and what **Move** starts, what the
//! row says while the worktree moves, and what its buttons ask of the hosts.

use std::path::PathBuf;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use koyo_agent::protocol::ids::ThreadId;
use koyo_gateway_control::{Behind, DeviceId, Service};
use koyo_term_control::Status;
use koyo_workspace_control::{
    Arriving, Asked, Code, Facts, Failure, Head, Listing, MoveId, MoveState, Moving, OfferedFile,
    Reason, Request, Started, Terminal, Unmovable, WorktreeId,
};
use serde_json::Value;

use super::menu::destinations;
use super::row::{Offer, Said, said};
use super::sheet::MoveSheet;
use super::words::{HostName, Names, sheet_lines};
use super::{CancelMove, DiscardItsChanges};
use crate::hosts::{self, Heard, Member};
use crate::model::BranchUnit;
use crate::modal;
use crate::place::HostId;
use crate::shell::Shell;
use crate::test_support::{init, shell_on};
use crate::workspace_service::stand_in::{
    StandIn, checkout, keeping, listed_by_service, main_checkout, reach_here, until,
};
use crate::workspace_service::told_facts;

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

fn json(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

/// What a host that has git says of itself.
fn facts() -> Facts {
    Facts {
        home: "/home/me".into(),
        shell: "/bin/zsh".into(),
        data_dir: "/data".into(),
        worktrees_dir: "/work".into(),
        worktrees_dir_chosen: false,
        waits_for_login: false,
        git: Some("2.47.3".into()),
    }
}

/// The pool: this Mac, and `members`.
fn pool(members: Vec<Member>, cx: &mut TestAppContext) {
    cx.update(|cx| hosts::follow_pool(cx, Some((THIS, "Mac".to_owned())), members));
}

#[gpui_kit::test]
fn move_to_lists_the_other_hosts_this_mac_first_and_dims_those_that_cant_take_it(
    cx: &mut TestAppContext,
) {
    cx.update(init);
    let key = |byte| DeviceId::from_bytes([byte; 32]);
    let (mini, studio, attic) = (key(3), key(4), key(5));
    let behind = Member {
        behind: Some(Behind::ThatDevice {
            needs: "1.9".parse().unwrap(),
        }),
        ..Member::unreachable(studio, "studio")
    };
    let members = vec![
        Member::unreachable(BUILDBOX, "buildbox"),
        Member::unreachable(mini, "mini"),
        behind,
        Member::unreachable(attic, "attic"),
    ];
    pool(members, cx);
    cx.update(|cx| {
        hosts::heard(cx, &HostId::Member(mini), Service::Workspace, Heard::Failed);
        let without_git = Facts { git: None, ..facts() };
        told_facts(HostId::Member(attic), without_git, cx);
        told_facts(HostId::Member(BUILDBOX), facts(), cx);
    });

    let from_buildbox = cx.read(|cx| destinations(&HostId::Member(BUILDBOX), cx));
    let why = |words: &str| Some(words.to_owned());
    assert_eq!(
        from_buildbox,
        [
            (HostId::This, None),
            (HostId::Member(attic), why("git isn't installed on attic.")),
            (HostId::Member(mini), why("Offline")),
            (HostId::Member(studio), why("Needs Koyo 1.9 or later")),
        ],
        "this Mac first, then by name, each that can't take it with why"
    );
    let from_here = cx.read(|cx| destinations(&HostId::This, cx));
    let from_here: Vec<HostId> = from_here.into_iter().map(|(host, _)| host).collect();
    assert_eq!(from_here, [attic, BUILDBOX, mini, studio].map(HostId::Member), "but this Mac");
}

/// A move of fix-login from `from` to `to`, the latter known in the pool by `to_key`, as the
/// window names it.
fn named(from: HostName, (to, to_key): (HostName, DeviceId)) -> Names {
    Names {
        branch: "fix-login".to_owned(),
        from,
        to,
        to_key,
    }
}

fn this_mac() -> HostName {
    HostName {
        within: "this Mac".to_owned(),
        starting: "This Mac".to_owned(),
    }
}

fn buildbox() -> HostName {
    HostName {
        within: "buildbox".to_owned(),
        starting: "buildbox".to_owned(),
    }
}

fn terminal(name: &str) -> Terminal {
    Terminal {
        name: name.to_owned(),
        status: Status::Running,
        reason: String::new(),
        chat: None,
    }
}

fn offered(path: &str) -> OfferedFile {
    OfferedFile {
        path: path.to_owned(),
        size: 12,
    }
}

#[test]
fn the_sheet_says_what_goes_what_waits_and_what_stops() {
    let first = Asked::Movable {
        chats: vec![ThreadId("t".into())],
        terminals: vec![terminal("dev"), terminal("tests")],
        arrival: Arriving::First {
            files: vec![offered(".env")],
        },
    };
    assert_eq!(
        sheet_lines(&named(this_mac(), (buildbox(), BUILDBOX)), 2, &first),
        [
            "Its commits, its uncommitted changes and its 2 chats go to buildbox. This Mac keeps \
             a copy to come back to.",
            "It moves when its chats finish.",
            "Its 2 terminals stop: dev, tests.",
            "These files git ignores go too:",
        ]
    );
    let parked = Asked::Movable {
        chats: Vec::new(),
        terminals: Vec::new(),
        arrival: Arriving::Parked,
    };
    assert_eq!(
        sheet_lines(&named(buildbox(), (this_mac(), THIS)), 0, &parked),
        ["Its commits and its uncommitted changes go to this Mac. buildbox keeps a copy to come \
          back to."],
        "to this Mac, from another host"
    );
    let ahead = Asked::Unmovable(Unmovable {
        reason: Reason::BranchAhead,
        message: "the service's words".into(),
    });
    assert_eq!(
        sheet_lines(&named(buildbox(), (this_mac(), THIS)), 1, &ahead),
        ["This Mac has commits on fix-login that buildbox doesn't."],
        "4.6's sentence, worded by the window"
    );
}

#[gpui_kit::test]
fn the_row_says_how_the_move_stands_and_offers_what_can_be_done(cx: &mut TestAppContext) {
    cx.update(init);
    pool(vec![Member::unreachable(BUILDBOX, "buildbox")], cx);
    let worktree = koyo_git::Worktree {
        path: "/work/fix-login".into(),
        head: koyo_git::Head::Branch("fix-login".into()),
        is_main: false,
    };
    let row = |(host, to): (HostId, DeviceId), state: Option<MoveState>, cx: &TestAppContext| {
        let mut unit = BranchUnit::new(WorktreeId("w".into()), host, worktree.clone());
        unit.moving = state.map(|state| Moving { to, state });
        cx.read(|cx| said(&unit, cx))
    };
    let away = (HostId::This, BUILDBOX);
    let said = |line: &str, why: Option<&str>, offers: Vec<Offer>| Said {
        line: line.to_owned(),
        why: why.map(str::to_owned),
        offers,
    };
    assert_eq!(row(away, None, cx), None, "it doesn't move");
    assert_eq!(
        row(away, Some(MoveState::Waiting { chats: 1 }), cx),
        Some(said("Moves to buildbox when its chat finishes", None, vec![Offer::Cancel]))
    );
    assert_eq!(
        row(away, Some(MoveState::Waiting { chats: 2 }), cx),
        Some(said("Moves to buildbox when its 2 chats finish", None, vec![Offer::Cancel]))
    );
    assert_eq!(
        row(away, Some(MoveState::Moving), cx),
        Some(said("Moving to buildbox…", None, Vec::new()))
    );
    let failed = |reason| {
        Some(MoveState::Failed(Unmovable {
            reason,
            message: "the service's words".into(),
        }))
    };
    assert_eq!(
        row(away, failed(Reason::ParkedChanged), cx),
        Some(said(
            "Couldn't move to buildbox",
            Some("buildbox's copy of fix-login changed after the work left it."),
            vec![Offer::Discard, Offer::TryAgain],
        ))
    );
    let detail = Reason::Failed {
        detail: "git said no.".into(),
    };
    assert_eq!(
        row(away, failed(detail), cx),
        Some(said("Couldn't move to buildbox", Some("git said no."), vec![Offer::TryAgain]))
    );
    let back = (HostId::Member(BUILDBOX), THIS);
    assert_eq!(
        row(back, failed(Reason::BranchAhead), cx),
        Some(said(
            "Couldn't move to this Mac",
            Some("This Mac has commits on fix-login that buildbox doesn't."),
            vec![Offer::TryAgain],
        )),
        "this Mac named as the person calls it"
    );
}

/// A window over a project whose worktree fix-login is on this Mac, which a stand-in serves,
/// answering a move's calls as `here` says; and buildbox in the pool, whose service a stand-in
/// serves as `there` says of them.
struct Moves {
    window: AnyWindowHandle,
    shell: Entity<Shell>,
    root: PathBuf,
    worktree: WorktreeId,
    here: StandIn,
    there: StandIn,
}

type Answers = fn(&Request) -> Option<Value>;

fn moves(name: &str, (here, there): (Answers, Answers), cx: &mut TestAppContext) -> Moves {
    let (window, shell, root) = shell_on(name, cx);
    let fix = root.with_file_name(format!("{name}-fix"));
    let fix = checkout(&fix, Head::Branch("fix-login".into()), false);
    let listed = vec![main_checkout(&root), fix];
    let worktree = listed[1].id.clone();
    let keeps = keeping(&[&root]);
    let refused =
        |request: &Request| Failure::new(Code::Invalid, format!("not asked: {request:?}"));
    let (here_stand_in, client) = StandIn::start(move |request| match request {
        Request::FollowWorktrees { .. } | Request::ListWorktrees { .. } => Ok(json(Listing {
            worktrees: listed.clone(),
            user: None,
        })),
        Request::AskMove { .. }
        | Request::StartMove { .. }
        | Request::CancelMove { .. }
        | Request::DiscardParkedChanges { .. } => here(request).ok_or_else(|| refused(request)),
        other => keeps(other),
    });
    let elsewhere = keeping(&[]);
    let (there_stand_in, connect) = StandIn::serve(move |request| match there(request) {
        Some(answer) => Ok(answer),
        None => elsewhere(request),
    });
    cx.update(|cx| reach_here(client, cx));
    let member = Member {
        workspace: Box::new(connect),
        ..Member::unreachable(BUILDBOX, "buildbox")
    };
    pool(vec![member], cx);
    listed_by_service(&shell, cx);
    Moves {
        window,
        shell,
        root,
        worktree,
        here: here_stand_in,
        there: there_stand_in,
    }
}

impl Moves {
    /// Opens the sheet of fix-login's move to buildbox, as **Move to** does.
    fn open_sheet(&self, cx: &mut TestAppContext) -> Entity<MoveSheet> {
        let of = (self.worktree.clone(), HostId::Member(BUILDBOX));
        cx.update_window(self.window, |_, window, cx| {
            self.shell.update(cx, |shell, cx| shell.open_move(of, false, window, cx));
        })
        .unwrap();
        until(cx, "the sheet", |cx| cx.read(modal::current::<MoveSheet>).is_some());
        cx.read(modal::current::<MoveSheet>).unwrap()
    }

    /// Has the window do `action`, as a row's button does.
    fn dispatch(&self, action: Box<dyn gpui_kit::Action>, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| window.dispatch_action(action, cx)).unwrap();
        cx.run_until_parked();
    }

    /// Has this Mac's listing say fix-login's move to buildbox stands as `state`.
    fn stands(&self, state: MoveState, cx: &mut TestAppContext) {
        let id = self.worktree.clone();
        self.shell.update(cx, |shell, cx| {
            let (project, branch) = shell.workspace.unit_of(&id).unwrap();
            let unit = shell.workspace.unit_mut(project, branch).unwrap();
            unit.moving = Some(Moving { to: BUILDBOX, state });
            cx.notify();
        });
    }
}

fn first_arrival(request: &Request) -> Option<Value> {
    match request {
        Request::AskMove { .. } => Some(json(Asked::Movable {
            chats: Vec::new(),
            terminals: vec![terminal("dev")],
            arrival: Arriving::First {
                files: vec![offered(".env"), offered("data/seed.db")],
            },
        })),
        Request::StartMove { .. } => Some(json(Started {
            id: MoveId("m".into()),
        })),
        Request::CancelMove { .. } => Some(Value::Object(serde_json::Map::new())),
        _ => None,
    }
}

fn nothing(_: &Request) -> Option<Value> {
    None
}

#[gpui_kit::test]
fn the_sheet_says_what_its_host_answered_and_move_starts_it_with_the_files_ticked(
    cx: &mut TestAppContext,
) {
    let moves = moves("moves-sheet", (first_arrival, nothing), cx);
    let sheet = moves.open_sheet(cx);
    let answered =
        |cx: &mut TestAppContext| sheet.read_with(cx, |sheet, _| !sheet.offered().is_empty());
    until(cx, "the host's answer", answered);
    let says = cx.read(|cx| (sheet.read(cx).lines(cx), sheet.read(cx).offered()));
    assert_eq!(
        says.0,
        [
            "Its commits and its uncommitted changes go to buildbox. This Mac keeps a copy to \
             come back to.",
            "Its terminal stops: dev.",
            "These files git ignores go too:",
        ]
    );
    assert_eq!(says.1, [(".env".to_owned(), true), ("data/seed.db".to_owned(), true)], "ticked");
    let over = cx.read(modal::window).unwrap();
    cx.update_window(over, |_, window, cx| {
        sheet.update(cx, |sheet, cx| {
            sheet.tick(1, false);
            sheet.start(window, cx);
        });
    })
    .unwrap();
    let started = Request::StartMove {
        project: moves.root.clone(),
        worktree: moves.worktree.clone(),
        to: BUILDBOX,
        files: vec![".env".to_owned()],
    };
    until(cx, "the move started", |_| moves.here.asked().contains(&started));
    until(cx, "the sheet gone", |cx| cx.read(modal::current::<MoveSheet>).is_none());
    let asked = Request::AskMove {
        project: moves.root.clone(),
        worktree: moves.worktree.clone(),
        to: BUILDBOX,
    };
    assert!(moves.here.asked().contains(&asked), "asked of the host it's on, by its id");
}

#[gpui_kit::test]
fn cancel_asks_the_host_to_cancel_the_move_that_waits(cx: &mut TestAppContext) {
    let moves = moves("moves-cancel", (first_arrival, nothing), cx);
    moves.stands(MoveState::Waiting { chats: 1 }, cx);
    moves.dispatch(Box::new(CancelMove(moves.worktree.clone())), cx);
    let cancelled = Request::CancelMove {
        project: moves.root.clone(),
        worktree: moves.worktree.clone(),
    };
    until(cx, "the move cancelled", |_| moves.here.asked().contains(&cancelled));
}

fn discards(request: &Request) -> Option<Value> {
    match request {
        Request::DiscardParkedChanges { .. } => Some(Value::Object(serde_json::Map::new())),
        _ => None,
    }
}

/// How this Mac answers a move to buildbox, whose parked copy changed.
fn parked_changed(request: &Request) -> Option<Value> {
    match request {
        Request::AskMove { .. } => Some(json(Asked::Unmovable(Unmovable {
            reason: Reason::ParkedChanged,
            message: "the service's words".into(),
        }))),
        _ => None,
    }
}

#[gpui_kit::test]
fn discarding_the_parked_copys_changes_is_asked_first_then_the_move_is_tried_again(
    cx: &mut TestAppContext,
) {
    let moves = moves("moves-discard", (parked_changed, discards), cx);
    let sheet = moves.open_sheet(cx);
    let answered = |cx: &mut TestAppContext| sheet.read_with(cx, MoveSheet::lines);
    until(cx, "the host's answer", |cx| answered(cx) != ["Checking…"]);
    assert_eq!(answered(cx), ["buildbox's copy of fix-login changed after the work left it."]);
    sheet.update(cx, |sheet, cx| sheet.discard(cx));
    cx.run_until_parked();
    assert!(cx.read(modal::window).is_some(), "the sheet asks");
    assert!(cx.read(modal::current::<MoveSheet>).is_none(), "the question in its place");

    let failed = Unmovable {
        reason: Reason::ParkedChanged,
        message: "the service's words".into(),
    };
    moves.stands(MoveState::Failed(failed), cx);
    moves.dispatch(Box::new(DiscardItsChanges(moves.worktree.clone())), cx);
    assert!(cx.read(modal::window).is_some(), "a question");
    assert!(cx.read(modal::current::<MoveSheet>).is_none(), "a question, not the sheet");
    let discarding = |asked: &Request| matches!(asked, Request::DiscardParkedChanges { .. });
    let early = moves.there.asked();
    assert!(!early.iter().any(discarding), "nothing discarded before the person says so");
    let of = (moves.worktree.clone(), HostId::Member(BUILDBOX));
    let over = moves.window;
    moves.shell.update(cx, |shell, cx| shell.discard_parked_changes(of, over, cx));
    let key = cx.read(|cx| {
        let shell = moves.shell.read(cx);
        shell.workspace.projects[0].key.clone()
    });
    let discarded = Request::DiscardParkedChanges {
        key,
        worktree: moves.worktree.clone(),
    };
    until(cx, "the parked copy's changes discarded", |_| moves.there.asked().contains(&discarded));
    until(cx, "the sheet again", |cx| cx.read(modal::current::<MoveSheet>).is_some());
    let asked = moves.here.asked();
    let asks = asked.iter().filter(|asked| matches!(asked, Request::AskMove { .. })).count();
    assert_eq!(asks, 2, "asked again: {asked:?}");
}
