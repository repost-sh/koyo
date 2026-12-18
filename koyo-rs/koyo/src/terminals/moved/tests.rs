//! Terminal tabs as their checkout moves to another host (`docs/hosts.md` H2, 4.1): a shell's
//! gets a new shell there, called as its own was when it was given the name, else after the shell
//! there; a chat's in its provider's own CLI the same chat there.

use gpui_kit::TestAppContext;
use koyo_gateway_control::DeviceId;
use koyo_term::Source;
use koyo_term_control::{CliChat, Handle, NameFrom, Naming, Place, Program, Selector};
use koyo_workspace_control::{MoveState, Moving};

use super::super::{Shown, Terminals};
use crate::chat::Chats;
use crate::cli_chat;
use crate::hosts::{self, Member};
use crate::model::{BranchUnit, Content, NewPane, Pane, Tab, Win, Workspace};
use crate::place::{HostId, Listed, Seat, WorktreeId};
use crate::test_support::{repo, select, shell_with};

const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

/// A window over this Mac's project with the worktree feat, selected, one tab on it: the shell
/// `dev`, given the name, terminal tab 7.
fn feat_with_a_shell() -> (Workspace, Terminals) {
    feat_with_a_shell_called("dev", NameFrom::Given)
}

/// As `feat_with_a_shell`, its shell called `name`, from `name_from`.
fn feat_with_a_shell_called(name: &str, name_from: NameFrom) -> (Workspace, Terminals) {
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
    workspace.new_tab(Win::Main, NewPane::Terminal);
    let pane = workspace
        .tab_shown_mut(Win::Main)
        .unwrap()
        .panes_mut()
        .remove(0);
    pane.content = Content::Terminal(Some(7));
    let mut terminals = Terminals::default();
    let source = Source::Existing {
        handle: Handle("term_dev".into()),
        name: name.into(),
        name_from,
    };
    let shown = Shown {
        host: HostId::This,
        source,
    };
    terminals.sources.insert(7, shown);
    terminals.follow_moves(&workspace);
    (workspace, terminals)
}

/// Beside feat's shell, a chat in Claude's own CLI, terminal tab 9, which ran as `term_chat`.
fn and_a_cli_chat(workspace: &mut Workspace, terminals: &mut Terminals) {
    let chat = cli_chat::mint("claude");
    let source = Source::Existing {
        handle: Handle("term_chat".into()),
        name: cli_chat::terminal_name(&chat),
        name_from: NameFrom::Given,
    };
    workspace.push_tab(Win::Main, Tab::Single(Pane::of_cli_chat(chat, 9)));
    terminals.sources.insert(
        9,
        Shown {
            host: HostId::This,
            source,
        },
    );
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

/// What terminal tab 7 opens, if it opens one: on which host, in which folder, by what name.
fn opens(terminals: &Terminals) -> Option<(HostId, Place, Naming)> {
    let shown = terminals.sources.get(&7)?;
    match &shown.source {
        Source::Open(request) => Some((shown.host, request.place.clone(), request.name.clone())),
        Source::Existing { .. } => None,
    }
}

#[test]
fn a_shell_tab_gets_a_new_shell_where_its_checkout_arrives_called_as_its_name_came() {
    let named = [
        ("dev", NameFrom::Given, None, Naming::Exactly("dev".into())),
        ("zsh", NameFrom::Made, None, Naming::Shell),
        ("zsh", NameFrom::Made, Some("zsh"), Naming::Shell),
        ("zsh", NameFrom::Made, Some("tests"), Naming::Exactly("tests".into())),
    ];
    for (name, name_from, renamed, called) in named {
        let (mut workspace, mut terminals) = feat_with_a_shell_called(name, name_from);
        if let Some(to) = renamed {
            terminals.renamed(HostId::This, &Handle("term_dev".into()), to);
        }
        moves(&mut workspace, Some(MoveState::Moving { environment: false }));
        assert!(terminals.follow_moves(&workspace).left.is_empty(), "under way, it stays");
        assert_eq!(opens(&terminals), None, "its terminal is where it was until it arrives");

        arrives(feat(&mut workspace));
        let moved = terminals.follow_moves(&workspace);
        assert!(moved.left.is_empty());
        let there = Place::worktree(Selector::Path("/home/me/feat".into()));
        assert_eq!(
            opens(&terminals),
            Some((HostId::Member(BUILDBOX), there, called)),
            "{name}, renamed {renamed:?}: a new shell on buildbox, in its folder there, called \
             so if given the name, else after buildbox's shell"
        );
    }
}

#[test]
fn a_tab_whose_terminal_ended_as_its_move_failed_closes_and_one_dragged_away_stays() {
    let (mut workspace, mut terminals) = feat_with_a_shell();
    moves(&mut workspace, Some(MoveState::Moving { environment: false }));
    terminals.ended_moving.insert(7);
    assert!(terminals.follow_moves(&workspace).left.is_empty(), "kept while it moves");
    moves(&mut workspace, Some(failed()));
    assert_eq!(terminals.follow_moves(&workspace).left, [7], "its move over where it was");

    let (mut workspace, mut terminals) = feat_with_a_shell();
    let tab = workspace.tab_shown_mut(Win::Main).unwrap().clone();
    let (project, branch) = workspace.unit_of(&WorktreeId("feat".into())).unwrap();
    workspace.close_tab(project, branch, 0);
    assert!(workspace.select_at(Win::Main, &Seat::here("/src/app")));
    workspace.push_tab(Win::Main, tab);
    let moved = terminals.follow_moves(&workspace);
    assert_eq!((moved.reopened, moved.left), (0, Vec::new()));
    assert_eq!(opens(&terminals), None, "dragged to another checkout, its terminal stays");
}

#[test]
fn a_cli_chats_tab_opens_its_chat_again_where_its_checkout_arrives_or_where_a_failed_move_left_it()
{
    let (mut workspace, mut terminals) = feat_with_a_shell();
    and_a_cli_chat(&mut workspace, &mut terminals);
    moves(&mut workspace, Some(MoveState::Moving { environment: false }));
    terminals.ended_moving.extend([7, 9]);
    assert!(terminals.follow_moves(&workspace).left.is_empty(), "kept while it moves");
    assert!(terminals.sources.contains_key(&9), "where it was until it arrives");
    arrives(feat(&mut workspace));
    assert!(terminals.follow_moves(&workspace).left.is_empty());
    assert!(!terminals.sources.contains_key(&9), "its chat opens as its view is made there");

    let (mut workspace, mut terminals) = feat_with_a_shell();
    and_a_cli_chat(&mut workspace, &mut terminals);
    moves(&mut workspace, Some(MoveState::Moving { environment: false }));
    terminals.ended_moving.extend([7, 9]);
    terminals.follow_moves(&workspace);
    moves(&mut workspace, Some(failed()));
    let moved = terminals.follow_moves(&workspace);
    assert_eq!(moved.left, [7], "the shell's tab closes as its terminal did, the chat's stays");
    assert!(!terminals.sources.contains_key(&9), "its CLI starts again where it is");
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
        let id = shared.terminals.add_chat();
        let tab = Tab::Single(Pane::of_cli_chat(chat.clone(), id));
        shared.workspace.push_tab(by, tab);
        let at = shared.workspace.branch(by).unwrap().id.clone();
        let (project, branch) = shared.workspace.unit_of(&at).unwrap();
        shared.workspace.unit_mut(project, branch).unwrap().moving = Some(Moving {
            to: BUILDBOX,
            state: MoveState::Moving { environment: false },
        });
        assert!(shared.chat_source(id, cx).is_none(), "its chats start nothing while it moves");

        arrives(shared.workspace.unit_mut(project, branch).unwrap());
        let Some(Shown {
            host,
            source: Source::Open(request),
        }) = shared.chat_source(id, cx)
        else {
            panic!("the chat opens where its checkout arrived");
        };
        assert_eq!(host, buildbox);
        let there = Place::worktree(Selector::Path("/home/me/feat".into()));
        assert_eq!(request.place, there);
        assert_eq!(request.program, Some(Program::Chat(chat.clone())), "the same chat, resumed there");
        assert_eq!(request.name, Naming::Exactly(cli_chat::terminal_name(&chat)));
    });
}
