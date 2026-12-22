//! Terminal tabs as their checkout moves to another host (`docs/hosts.md` H2, 4.1): a shell's
//! gets a new shell there; a chat's in its provider's own CLI the same chat there.

use gpui_kit::TestAppContext;
use koyo_gateway_control::DeviceId;
use koyo_term_control::{CliChat, CloseAfterExit, Place, Program, Selector};
use koyo_workspace_control::{MoveState, Moving};

use super::super::Terminals;
use super::super::renew::renewal;
use crate::chat::Chats;
use crate::cli_chat;
use crate::hosts::{self, Member};
use crate::model::{BranchUnit, Pane, Tab, Win, Workspace};
use crate::place::{HostId, Listed, Seat, WorktreeId};
use crate::test_support::{repo, select, shell_with, term, terminal_pane};

const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

/// A window over this Mac's project with the worktree feat, selected, one tab on it: a shell,
/// `term_dev`.
fn feat_with_a_shell() -> (Workspace, Terminals) {
    let mut workspace = Workspace::of_stand_ins([Seat::here("/src/app")]);
    let main = koyo_git::Worktree {
        path: "/src/app".into(),
        head: koyo_git::Head::Branch("main".into()),
        is_main: true,
    };
    let feat = koyo_git::Worktree {
        path: "/work/feat".into(),
        head: koyo_git::Head::Branch("feat".into()),
        is_main: false,
    };
    let listed = vec![
        Listed::unmoved(WorktreeId("main".into()), main),
        Listed::unmoved(WorktreeId("feat".into()), feat),
    ];
    workspace.set_worktrees((0, HostId::This), listed, &[]);
    assert!(workspace.select_at(Win::Main, &Seat::here("/work/feat")));
    workspace.push_tab(Win::Main, Tab::Single(terminal_pane("term_dev")));
    let mut terminals = Terminals::default();
    terminals.follow_moves(&workspace);
    (workspace, terminals)
}

/// Beside feat's shell, a chat in Claude's own CLI, which runs as `term_chat`.
fn and_a_cli_chat(workspace: &mut Workspace, terminals: &mut Terminals) {
    let chat = cli_chat::mint("claude");
    let pane = Pane::of_cli_chat(chat, Some(term("term_chat")));
    workspace.push_tab(Win::Main, Tab::Single(pane));
    terminals.follow_moves(workspace);
}

fn feat(workspace: &mut Workspace) -> &mut BranchUnit {
    let (project, branch) = workspace.unit_of(&WorktreeId("feat".into())).unwrap();
    workspace.unit_mut(project, branch).unwrap()
}

/// feat, its move to buildbox standing as `state`, or none.
fn moves(workspace: &mut Workspace, state: Option<MoveState>) {
    feat(workspace).moving = state.map(|state| Moving { to: BUILDBOX, state });
}

/// feat, arrived on buildbox at `/home/me/feat`, its move over.
fn arrives(unit: &mut BranchUnit) {
    unit.host = HostId::Member(BUILDBOX);
    unit.worktree.path = "/home/me/feat".into();
    unit.moving = None;
}

fn failed() -> MoveState {
    MoveState::Failed {
        reason: koyo_workspace_control::Reason::Failed {
            detail: "git said no.".into(),
        },
    }
}

/// What the shell's pane opens in place of `term_dev`, if it ended for good: on which host, in
/// which folder, running what.
fn opens(workspace: &Workspace, terminals: &Terminals) -> Option<(HostId, Place, Option<Program>)> {
    let dev = term("term_dev");
    if !terminals.renews(&dev) {
        return None;
    }
    let (host, request) = renewal(workspace, &dev, CloseAfterExit::Never)?;
    Some((host, request.place, request.program))
}

#[test]
fn a_shell_tab_gets_a_new_shell_where_its_checkout_arrives() {
    let (mut workspace, mut terminals) = feat_with_a_shell();
    moves(&mut workspace, Some(MoveState::Moving { environment: false }));
    assert!(terminals.follow_moves(&workspace).left.is_empty(), "under way, it stays");
    assert_eq!(
        opens(&workspace, &terminals),
        None,
        "its terminal is where it was until it arrives"
    );

    arrives(feat(&mut workspace));
    let moved = terminals.follow_moves(&workspace);
    assert!(moved.left.is_empty());
    let there = Place::worktree(Selector::Path("/home/me/feat".into()));
    assert_eq!(
        opens(&workspace, &terminals),
        Some((HostId::Member(BUILDBOX), there, Some(Program::Shell))),
        "a new shell on buildbox, in its folder there"
    );
}

#[test]
fn a_tab_whose_terminal_ended_as_its_move_failed_closes_and_one_dragged_away_stays() {
    let (mut workspace, mut terminals) = feat_with_a_shell();
    moves(&mut workspace, Some(MoveState::Moving { environment: false }));
    terminals.ended_moving.insert(term("term_dev"));
    assert!(terminals.follow_moves(&workspace).left.is_empty(), "kept while it moves");
    moves(&mut workspace, Some(failed()));
    assert_eq!(terminals.follow_moves(&workspace).left, [term("term_dev")], "its move over where it was");

    let (mut workspace, mut terminals) = feat_with_a_shell();
    let tab = workspace.tab_shown_mut(Win::Main).unwrap().clone();
    let (project, branch) = workspace.unit_of(&WorktreeId("feat".into())).unwrap();
    workspace.close_tab(project, branch, 0);
    assert!(workspace.select_at(Win::Main, &Seat::here("/src/app")));
    workspace.push_tab(Win::Main, tab);
    let moved = terminals.follow_moves(&workspace);
    assert_eq!((moved.reopened, moved.left), (0, Vec::new()));
    assert_eq!(opens(&workspace, &terminals), None, "dragged to another checkout, its terminal stays");
}

#[test]
fn a_cli_chats_tab_opens_its_chat_again_where_its_checkout_arrives_or_where_a_failed_move_left_it()
{
    let (mut workspace, mut terminals) = feat_with_a_shell();
    and_a_cli_chat(&mut workspace, &mut terminals);
    moves(&mut workspace, Some(MoveState::Moving { environment: false }));
    terminals.ended_moving.extend([term("term_dev"), term("term_chat")]);
    let moved = terminals.follow_moves(&workspace);
    assert!(moved.left.is_empty(), "kept while it moves");
    assert!(moved.chats.is_empty(), "where it was until it arrives");
    arrives(feat(&mut workspace));
    let moved = terminals.follow_moves(&workspace);
    assert!(moved.left.is_empty());
    assert_eq!(moved.chats, [term("term_chat")], "its chat opens again there once shown");

    let (mut workspace, mut terminals) = feat_with_a_shell();
    and_a_cli_chat(&mut workspace, &mut terminals);
    moves(&mut workspace, Some(MoveState::Moving { environment: false }));
    terminals.ended_moving.extend([term("term_dev"), term("term_chat")]);
    terminals.follow_moves(&workspace);
    moves(&mut workspace, Some(failed()));
    let moved = terminals.follow_moves(&workspace);
    assert_eq!(moved.left, [term("term_dev")], "the shell's tab closes as its terminal did, the chat's stays");
    assert_eq!(moved.chats, [term("term_chat")], "its CLI starts again where it is");
}

#[gpui_kit::test]
fn a_cli_chat_opens_as_the_same_chat_on_the_host_its_checkout_moved_to_and_not_while_it_moves(
    cx: &mut TestAppContext,
) {
    let root = repo("cli-chat-moves", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(BUILDBOX, "buildbox")]));
    cx.run_until_parked();
    let buildbox = HostId::Member(BUILDBOX);
    let theirs = shell.read_with(cx, |shell, cx| {
        (shell.shared.read(cx).chat_tabs.of(&buildbox).unwrap()).clone()
    });
    theirs.update(cx, Chats::connect);
    cx.run_until_parked();

    let chat: CliChat = cli_chat::mint("claude");
    let by = shell.read_with(cx, |shell, _| shell.win);
    let shared = shell.read_with(cx, |shell, _| shell.shared.clone());
    shared.update(cx, |shared, cx| {
        let tab = Tab::Single(Pane::of_cli_chat(chat.clone(), None));
        shared.workspace.push_tab(by, tab);
        let at = shared.workspace.branch(by).unwrap().id.clone();
        let (project, branch) = shared.workspace.unit_of(&at).unwrap();
        shared.workspace.unit_mut(project, branch).unwrap().moving = Some(Moving {
            to: BUILDBOX,
            state: MoveState::Moving { environment: false },
        });
        assert!(shared.chat_opening(&chat, cx).is_none(), "its chats start nothing while it moves");

        arrives(shared.workspace.unit_mut(project, branch).unwrap());
        let Some((host, request)) = shared.chat_opening(&chat, cx) else {
            panic!("the chat opens where its checkout arrived");
        };
        assert_eq!(host, buildbox);
        let there = Place::worktree(Selector::Path("/home/me/feat".into()));
        assert_eq!(request.place, there);
        assert_eq!(request.program, Some(Program::Chat(chat.clone())), "the same chat, resumed there");
    });
}
