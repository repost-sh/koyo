//! Where the launcher's new chat opens (`chat_in`): the field shows it after the pill while the
//! kind is Chat, ← at the field's start and → at its end go through the agents installed, each
//! in Koyo's chat view and in its own CLI where it has one, and the one shown is the person's
//! from then on. A message typed for a chat in an agent's CLI is that CLI's first message.

use gpui_kit::{AnyWindowHandle, TestAppContext};

use super::{Kind, kind, launch, shell};
use crate::launcher::chat_in::{ChatIn, places};
use crate::providers::{self, KnownProvider};
use crate::settings::{self, Harness};
use crate::test_support::{cli_said, drawn, init_settings, press, pressed, said, two_agents};

/// Where new chats open, as the settings have it: the agent, and where its chats run.
fn opens_in(cx: &TestAppContext) -> (String, Harness) {
    cx.read(|cx| {
        let settings = settings::get(cx);
        (settings.default_chat_provider.clone(), settings.new_chats_run_in())
    })
}

/// The launcher open on its Chat kind, over a shell of its own.
fn chat_launcher(name: &str, cx: &mut TestAppContext) -> (AnyWindowHandle, AnyWindowHandle) {
    let (window, _, _) = shell(name, cx);
    cx.update(two_agents);
    let (launcher_window, launcher) = launch(window, cx);
    press(launcher_window, "tab", cx);
    assert_eq!(kind(&launcher, cx), Kind::Chat);
    (window, launcher_window)
}

#[gpui_kit::test]
fn the_arrows_go_through_where_a_new_chat_opens_and_the_settings_keep_it(
    cx: &mut TestAppContext,
) {
    let (_, launcher) = chat_launcher("launcher-chat-in", cx);
    assert!(drawn(launcher, "launcher-chat-in", cx).is_some());
    assert_eq!(opens_in(cx), ("claude".to_owned(), Harness::Koyo));
    pressed(launcher, "right", cx);
    assert_eq!(opens_in(cx), ("claude".to_owned(), Harness::Cli));
    pressed(launcher, "right", cx);
    assert_eq!(opens_in(cx), ("antigravity".to_owned(), Harness::Koyo));
    pressed(launcher, "left", cx);
    pressed(launcher, "left", cx);
    pressed(launcher, "left", cx);
    assert_eq!(opens_in(cx), ("antigravity".to_owned(), Harness::Cli), "round the end");
}

#[gpui_kit::test]
fn the_arrows_move_the_caret_inside_what_is_typed(cx: &mut TestAppContext) {
    let (_, launcher) = chat_launcher("launcher-chat-in-typed", cx);
    cx.simulate_input(launcher, "fix");
    pressed(launcher, "left", cx);
    assert_eq!(opens_in(cx), ("claude".to_owned(), Harness::Koyo), "← moved the caret");
    pressed(launcher, "right", cx);
    assert_eq!(opens_in(cx), ("claude".to_owned(), Harness::Koyo), "→ moved it back");
    pressed(launcher, "right", cx);
    assert_eq!(opens_in(cx), ("claude".to_owned(), Harness::Cli), "→ at the end");
}

#[gpui_kit::test]
fn another_kind_shows_no_place_and_its_arrows_change_none(cx: &mut TestAppContext) {
    let (_, launcher) = chat_launcher("launcher-chat-in-kinds", cx);
    press(launcher, "tab", cx);
    assert!(drawn(launcher, "launcher-chat-in", cx).is_none());
    pressed(launcher, "right", cx);
    assert_eq!(opens_in(cx), ("claude".to_owned(), Harness::Koyo));
}

#[gpui_kit::test]
fn an_agent_without_a_chat_view_opens_its_chats_in_its_own_cli_alone(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init_settings(cx);
        let opencode = said(KnownProvider::Opencode, Some(cli_said("/opt/homebrew/bin/opencode")));
        providers::statuses_heard(vec![said(KnownProvider::Claude, None), opencode], cx);
        let claude = ChatIn { provider: KnownProvider::Claude, runs_in: Harness::Koyo };
        let opencode = ChatIn { provider: KnownProvider::Opencode, runs_in: Harness::Cli };
        assert_eq!(places(cx), [claude, opencode]);
        assert_eq!(opencode.label(), "OpenCode · CLI");
    });
}
