//! A remote worktree's Editor: its follow on its host, whose workspace service a stand-in plays,
//! each state it's told in the pane's words, and the follow taken up again by itself once the host
//! can be reached, whether it hung up or wasn't known yet; and its workbench's address.

use gpui_kit::{Entity, TestAppContext};
use koyo_gateway_control::{DeviceId, System};

use super::*;
use crate::hosts::{self, Member, Pool, over_pipes};
use crate::workspace_service::stand_in::{Call, StandIn, keeping, until};

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);
const PROJECT: &str = "/home/me/app";
const CHECKOUT: &str = "/var/lib/koyo/work/app-fix";
const WORKTREE: &str = "01a27b8e-c4ee-76e8-bbc0-bd32b364befa";

/// The worktree on buildbox whose Editor the tests show.
fn opened() -> Opened {
    Opened::On {
        seat: seat(),
        project: PathBuf::from(PROJECT),
        worktree: WorktreeId(WORKTREE.into()),
    }
}

fn seat() -> Seat {
    Seat {
        host: HostId::Member(BUILDBOX),
        path: PathBuf::from(CHECKOUT),
    }
}

/// The app's Editors, set up as the app sets them up, the stand-in's threads let wake the test.
fn editors(cx: &mut TestAppContext) -> Entity<Editors> {
    cx.executor().allow_parking();
    cx.update(crate::test_support::init);
    cx.update(Editors::global)
}

/// buildbox joins the pool, its workspace service the stand-in it returns.
fn buildbox(cx: &mut TestAppContext) -> StandIn {
    let (there, connect) = StandIn::serve(keeping(&[Path::new(PROJECT)]));
    let member = Member {
        system: System::Linux,
        workspace: over_pipes(connect),
        ..Member::unreachable(BUILDBOX, "buildbox")
    };
    let pool = Pool::On {
        this: (THIS, "Mac".to_owned()),
        members: vec![member],
    };
    cx.update(|cx| hosts::follow_pool(cx, Some(pool)));
    there
}

/// A view shows the worktree's Editor.
fn attach(editors: &Entity<Editors>, cx: &mut TestAppContext) {
    let view = editors.entity_id();
    editors.update(cx, |editors, cx| editors.attach_remote(&opened(), view, cx));
}

fn status(editors: &Entity<Editors>, cx: &TestAppContext) -> Status {
    cx.read(|cx| editors.read(cx).remote_status(&seat()))
}

/// How many times the worktree's Editor was followed on `there`.
fn follows(there: &StandIn) -> usize {
    let follow = Call::FollowEditor {
        project: PathBuf::from(PROJECT),
        worktree: WorktreeId(WORKTREE.into()),
    };
    there.asked().iter().filter(|call| **call == follow).count()
}

#[gpui_kit::test]
fn a_remote_editor_follows_its_host_says_each_state_and_sends_what_it_shows(cx: &mut TestAppContext) {
    let editors = editors(cx);
    let there = buildbox(cx);
    attach(&editors, cx);
    until(cx, "the Editor followed on buildbox", |_| follows(&there) == 1);
    let worktree = WorktreeId(WORKTREE.into());

    there.tell_editor(&worktree, EditorState::Starting { waits_for_container: true });
    until(cx, "waits for the container", |cx| status(&editors, cx) == Status::Waiting);
    there.tell_editor(&worktree, EditorState::Down(EditorDown::Ended));
    let stopped = Status::Failed("The Editor's server on buildbox stopped.".into());
    until(cx, "says its server stopped", |cx| status(&editors, cx) == stopped);

    let _shown = editors.update(cx, |editors, cx| editors.show_remote(&opened(), EditorShow::Changes, cx));
    let show = Call::ShowInEditor {
        project: PathBuf::from(PROJECT),
        worktree,
        show: EditorShow::Changes,
    };
    until(cx, "Changes sent to buildbox", |_| there.asked().contains(&show));
}

#[gpui_kit::test]
fn a_remote_editor_whose_host_hangs_up_says_so_and_follows_again_by_itself(cx: &mut TestAppContext) {
    let editors = editors(cx);
    let there = buildbox(cx);
    attach(&editors, cx);
    until(cx, "the Editor followed on buildbox", |_| follows(&there) == 1);

    there.hang_up();
    let unreached = Status::Unreached("Can't reach buildbox.".into());
    until(cx, "says buildbox can't be reached", |cx| status(&editors, cx) == unreached);
    until(cx, "followed again", |_| follows(&there) == 2);
    there.tell_editor(&WorktreeId(WORKTREE.into()), EditorState::Starting { waits_for_container: false });
    until(cx, "starting again", |cx| status(&editors, cx) == Status::Starting);
}

#[gpui_kit::test]
fn a_remote_editor_opened_before_its_host_is_known_follows_it_once_it_is(cx: &mut TestAppContext) {
    let editors = editors(cx);
    attach(&editors, cx);
    let unreached = Status::Unreached("Can't reach the host.".into());
    until(cx, "says the host can't be reached", |cx| status(&editors, cx) == unreached);

    let there = buildbox(cx);
    until(cx, "followed once buildbox is known", |_| follows(&there) == 1);
}

#[test]
fn a_remote_workbench_is_its_worktrees_own_localhost_origin_with_its_folder_and_secret() {
    let worktree = WorktreeId(WORKTREE.into());
    let made = workbench(&worktree, (6284, Path::new("/var/lib/koyo/work/app")), "5ec2e7".into());
    assert_eq!(made.server, format!("http://{WORKTREE}.localhost:6284/"));
    assert_eq!(made.url, format!("{}?folder=%2Fvar%2Flib%2Fkoyo%2Fwork%2Fapp", made.server));
    assert_eq!(made.cookie.value, "5ec2e7");
}

#[test]
fn an_editor_down_on_a_host_says_why_in_the_hosts_name() {
    let said = [
        down_words(&EditorDown::Missing, "vmi"),
        down_words(&EditorDown::Failed("it broke".into()), "vmi"),
        down_words(&EditorDown::Ended, "vmi"),
    ];
    assert_eq!(said, [
        "vmi's Koyo has no Editor. Update it in Settings › Devices.",
        "The Editor couldn't start on vmi: it broke",
        "The Editor's server on vmi stopped.",
    ]);
}
