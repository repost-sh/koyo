//! Moving a worktree as the window offers it (`docs/hosts.md` 4.6, 6.1, 6.2): what the sheet says
//! and what **Move** starts, off for a move Cloud can't take (`docs/cloud.md` 6.4), and what a
//! row's buttons ask of the hosts. What **Move to** lists is `menu`'s.

use std::path::PathBuf;
use std::sync::Mutex;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::moves::Chat;
use koyo_gateway_control::DeviceId;
use koyo_term_control::Status;
use koyo_workspace_control::words::{Named, Naming};
use koyo_workspace_control::{
    Arriving, Asked, Code, Destination, Failure, Going, Head, Listing, MoveId, MoveState, Moving,
    OfferedFile, Readiness, Reason, Request, Started, Terminal, Unready, WorktreeId,
};
use serde_json::Value;

use super::sheet::{CHECKING, MoveSheet};
use super::words::sheet_lines;
use super::{CancelMove, DiscardItsChanges};
use crate::checklist::{Line, Mark};
use crate::hosts::{self, Member, Pool};
use crate::modal;
use crate::place::HostId;
use crate::shell::Shell;
use crate::test_support::shell_on;
use crate::workspace_service::stand_in::{
    StandIn, checkout, keeping, listed_by_service, main_checkout, reach_here, until,
};

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

fn json(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

/// The pool: this Mac, and `members`.
fn pool(members: Vec<Member>, cx: &mut TestAppContext) {
    cx.update(|cx| hosts::follow_pool(cx, Some(Pool::On { this: (THIS, "Mac".to_owned()), members })));
}

/// A move of fix-login from `from` to `to`, the latter known in the pool by `to_device`, as the
/// window names it.
fn named(from: Named, (to, to_device): (Named, DeviceId)) -> Naming {
    Naming {
        branch: "fix-login".to_owned(),
        from,
        to,
        to_device: Some(to_device),
    }
}

fn this_mac() -> Named {
    Named {
        within: "this Mac".to_owned(),
        starting: "This Mac".to_owned(),
    }
}

fn buildbox() -> Named {
    Named::as_is("buildbox")
}

fn chat(id: &str, at_work: bool) -> Chat {
    Chat {
        thread_id: ThreadId(id.into()),
        at_work,
    }
}

/// What a host answers of a move that would arrive on `host` as `arrival` says.
fn arrives(host: DeviceId, arrival: Arriving) -> Vec<Destination> {
    let going = Going::Arrives { arrival };
    vec![Destination { host, going }]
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
        chats: vec![chat("t", true), chat("u", false)],
        terminals: vec![terminal("dev"), terminal("tests")],
        destinations: arrives(
            BUILDBOX,
            Arriving::First {
                files: vec![offered(".env")],
            },
        ),
    };
    assert_eq!(
        sheet_lines(&named(this_mac(), (buildbox(), BUILDBOX)), &first),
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
        destinations: arrives(THIS, Arriving::Parked),
    };
    assert_eq!(
        sheet_lines(&named(buildbox(), (this_mac(), THIS)), &parked),
        ["Its commits and its uncommitted changes go to this Mac. buildbox keeps a copy to come \
          back to."],
        "to this Mac, from another host"
    );
    let ahead = Asked::Movable {
        chats: vec![chat("t", false)],
        terminals: Vec::new(),
        destinations: vec![Destination {
            host: THIS,
            going: Going::Stopped {
                reason: Reason::BranchAhead,
            },
        }],
    };
    assert_eq!(
        sheet_lines(&named(buildbox(), (this_mac(), THIS)), &ahead),
        ["This Mac has commits on fix-login that buildbox doesn't."],
        "4.6's sentence, worded by the window"
    );
    let unmovable = Asked::Unmovable {
        reason: Reason::MainCheckout,
    };
    assert_eq!(
        sheet_lines(&named(this_mac(), (buildbox(), BUILDBOX)), &unmovable),
        ["fix-login is a main checkout, which stays where it is."],
        "of the worktree itself, to any host"
    );
    assert_eq!(
        sheet_lines(&named(this_mac(), (buildbox(), BUILDBOX)), &parked),
        ["Offline"],
        "a host the answer doesn't name"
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
            destinations: arrives(
                BUILDBOX,
                Arriving::First {
                    files: vec![offered(".env"), offered("data/seed.db")],
                },
            ),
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

/// What a move asks of this Mac waits on this while a test holds it, so the sheet is seen before
/// this Mac answers.
static UNANSWERED: Mutex<()> = Mutex::new(());

/// How this Mac answers a first arrival at buildbox, once a test lets it (`UNANSWERED`).
fn held_first_arrival(request: &Request) -> Option<Value> {
    drop(UNANSWERED.lock());
    first_arrival(request)
}

/// The words of what the sheet says under its title.
fn said(sheet: &Entity<MoveSheet>, cx: &mut TestAppContext) -> Vec<String> {
    cx.read(|cx| sheet.read(cx).lines(cx).into_iter().map(|line| line.words).collect())
}

/// Whether the sheet says what the host answered: no line of it under way.
fn answered(sheet: &Entity<MoveSheet>, cx: &mut TestAppContext) -> bool {
    cx.read(|cx| sheet.read(cx).lines(cx).iter().all(|line| line.mark.is_none()))
}

/// Until the host answers, the sheet says it checks what goes with the worktree, a spinner
/// turning beside that and no "…", and **Move** is off (`docs/hosts.md` 6.2).
#[gpui_kit::test]
fn until_its_host_answers_the_sheet_says_it_checks_beside_a_spinner(cx: &mut TestAppContext) {
    let held = UNANSWERED.lock().unwrap();
    let moves = moves("moves-checking", (held_first_arrival, nothing), cx);
    let sheet = moves.open_sheet(cx);
    let lines = cx.read(|cx| sheet.read(cx).lines(cx));
    assert_eq!(lines, [Line::marked(Mark::Working, CHECKING)]);
    assert!(!CHECKING.contains('…'));
    assert!(!cx.read(|cx| sheet.read(cx).movable(cx)), "Move is off");
    drop(held);
    until(cx, "the host's answer", |cx| answered(&sheet, cx));
    assert!(said(&sheet, cx).contains(&"Its terminal stops: dev.".to_owned()));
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
    let says = (said(&sheet, cx), cx.read(|cx| sheet.read(cx).offered()));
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

/// How this Mac answers asked of a move to buildbox, which can't be made as `reason` says.
fn stopped(request: &Request, reason: Reason) -> Option<Value> {
    match request {
        Request::AskMove { .. } => Some(json(Asked::Movable {
            chats: Vec::new(),
            terminals: Vec::new(),
            destinations: vec![Destination {
                host: BUILDBOX,
                going: Going::Stopped { reason },
            }],
        })),
        _ => None,
    }
}

/// How this Mac answers a move to buildbox, whose parked copy changed.
fn parked_changed(request: &Request) -> Option<Value> {
    stopped(request, Reason::ParkedChanged)
}

/// How this Mac answers a move of fix-login, which has no `.koyo/` environment, to buildbox, a
/// server.
fn no_environment(request: &Request) -> Option<Value> {
    stopped(request, Reason::NoEnvironment)
}

/// How this Mac answers a move to buildbox, a server where Incus isn't running.
fn not_ready(request: &Request) -> Option<Value> {
    let readiness = Readiness::NotReady {
        reason: Unready::NoIncus,
        done: Vec::new(),
        failed: None,
    };
    stopped(request, Reason::NotReady { readiness })
}

/// What the sheet of fix-login's move to buildbox says once this Mac answered as `here` does,
/// and whether **Move** starts it.
fn sheet_says(name: &str, here: Answers, cx: &mut TestAppContext) -> (Vec<String>, bool) {
    let moves = moves(name, (here, nothing), cx);
    let sheet = moves.open_sheet(cx);
    until(cx, "the host's answer", |cx| answered(&sheet, cx));
    (said(&sheet, cx), cx.read(|cx| sheet.read(cx).movable(cx)))
}

#[gpui_kit::test]
fn a_worktree_with_no_environment_can_t_move_to_cloud_and_move_is_off(cx: &mut TestAppContext) {
    let said = sheet_says("moves-no-environment", no_environment, cx);
    let why = "fix-login has no .koyo/ environment. Cloud needs one.";
    assert_eq!(said, (vec![why.to_owned()], false));
}

#[gpui_kit::test]
fn a_server_not_ready_for_cloud_says_why_in_its_readiness_s_words_and_move_is_off(
    cx: &mut TestAppContext,
) {
    let said = sheet_says("moves-not-ready", not_ready, cx);
    let why = "buildbox isn't ready for Cloud: Incus doesn't answer there. Run Add Server over \
               SSH again to set it up.";
    assert_eq!(said, (vec![why.to_owned()], false));
}

#[gpui_kit::test]
fn discarding_the_parked_copys_changes_is_asked_first_then_the_move_is_tried_again(
    cx: &mut TestAppContext,
) {
    let moves = moves("moves-discard", (parked_changed, discards), cx);
    let sheet = moves.open_sheet(cx);
    until(cx, "the host's answer", |cx| answered(&sheet, cx));
    assert_eq!(said(&sheet, cx), ["buildbox's copy of fix-login changed after the work left it."]);
    sheet.update(cx, |sheet, cx| sheet.discard(cx));
    cx.run_until_parked();
    assert!(cx.read(modal::window).is_some(), "the sheet asks");
    assert!(cx.read(modal::current::<MoveSheet>).is_none(), "the question in its place");

    moves.stands(
        MoveState::Failed {
            reason: Reason::ParkedChanged,
        },
        cx,
    );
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
