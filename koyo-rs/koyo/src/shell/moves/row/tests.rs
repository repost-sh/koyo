//! What a worktree's row says while it moves (`docs/hosts.md` 6.1), and while a server it moves
//! to makes the environment its project's work needs there (`docs/cloud.md` 3.6), and what it
//! offers.

use gpui_kit::TestAppContext;
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{MoveState, Moving, Reason, WorktreeId};

use super::{Offer, Said, said};
use crate::checklist::{Line, Mark};
use crate::hosts::{self, Member, Pool};
use crate::model::BranchUnit;
use crate::place::HostId;
use crate::test_support::init;

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

#[gpui_kit::test]
fn the_row_marks_how_the_move_stands_and_offers_what_can_be_done(cx: &mut TestAppContext) {
    cx.update(init);
    let members = vec![Member::unreachable(BUILDBOX, "buildbox")];
    cx.update(|cx| hosts::follow_pool(cx, Some(Pool::On { this: (THIS, "Mac".to_owned()), members })));
    let worktree = koyo_git::Worktree {
        path: "/work/fix-login".into(),
        head: koyo_git::Head::Branch("fix-login".into()),
        is_main: false,
    };
    let row = |(host, to): (HostId, DeviceId), state: Option<MoveState>, cx: &TestAppContext| {
        let mut unit = BranchUnit::new(WorktreeId("w".into()), host, worktree.clone());
        unit.moving = state.map(|state| Moving { to, state });
        cx.read(|cx| said(&unit, "monorepo", cx))
    };
    let away = (HostId::This, BUILDBOX);
    let waits = |line: &str| Said {
        line: Line::said(line),
        why: None,
        offers: vec![Offer::Cancel],
    };
    let moving = |line: &str| Said {
        line: Line::marked(Mark::Working, line),
        why: None,
        offers: Vec::new(),
    };
    let failed_to = |line: &str, why: &str, offers: Vec<Offer>| Said {
        line: Line::marked(Mark::Failed, line),
        why: Some(why.to_owned()),
        offers,
    };
    assert_eq!(row(away, None, cx), None, "it doesn't move");
    assert_eq!(
        row(away, Some(MoveState::Waiting { chats: 1 }), cx),
        Some(waits("Moves to buildbox when its chat finishes"))
    );
    assert_eq!(
        row(away, Some(MoveState::Waiting { chats: 2 }), cx),
        Some(waits("Moves to buildbox when its 2 chats finish"))
    );
    assert_eq!(
        row(away, Some(MoveState::Moving { environment: false }), cx),
        Some(moving("Moving to buildbox"))
    );
    assert_eq!(
        row(away, Some(MoveState::Moving { environment: true }), cx),
        Some(moving("Making monorepo's environment on buildbox")),
        "the chats still held while the server makes it"
    );
    let failed = |reason| Some(MoveState::Failed { reason });
    assert_eq!(
        row(away, failed(Reason::ParkedChanged), cx),
        Some(failed_to(
            "Couldn't move to buildbox",
            "buildbox's copy of fix-login changed after the work left it.",
            vec![Offer::Discard, Offer::TryAgain],
        ))
    );
    let detail = Reason::Failed {
        detail: "git said no.".into(),
    };
    assert_eq!(
        row(away, failed(detail), cx),
        Some(failed_to("Couldn't move to buildbox", "git said no.", vec![Offer::TryAgain]))
    );
    let back = (HostId::Member(BUILDBOX), THIS);
    assert_eq!(
        row(back, failed(Reason::BranchAhead), cx),
        Some(failed_to(
            "Couldn't move to this Mac",
            "This Mac has commits on fix-login that buildbox doesn't.",
            vec![Offer::TryAgain],
        )),
        "this Mac named as the person calls it"
    );
}
