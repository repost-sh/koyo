//! The details card's git, with real git against a remote of its own, and its changes row,
//! which shows them in the worktree's Editor.

use std::path::Path;
use std::process::Command;

use gpui_kit::{AppContext as _, Modifiers, TestAppContext, VisualTestContext, px};

use super::super::view::details::{commit_files, went_old};
use super::drawing::{card_up, settled, shell_with_chat, shown_chat, shows};
use crate::editor::Show;
use crate::modal;
use crate::popup::{self, Kind};
use crate::settings::{self, DetailsItem};
use crate::test_support::{
    click, draw, editors_asked, git, in_front, on_screen, scratch, tabs, write,
};

fn subject(folder: &Path) -> String {
    let log = Command::new("git")
        .args(["log", "-1", "--format=%s"])
        .current_dir(folder)
        .output();
    String::from_utf8(log.unwrap().stdout)
        .unwrap()
        .trim()
        .to_owned()
}

#[gpui_kit::test]
fn the_card_commits_what_changed_and_publishes_it(cx: &mut TestAppContext) {
    let (window, view, _) = shown_chat("chat-details-git", cx);
    in_front(window, true, cx);
    let folder = view.read_with(cx, |view, _| view.details_folder()).unwrap();
    let remote = scratch("chat-details-git-remote");
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    git(
        &folder,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    for (setting, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
    ] {
        git(&folder, &["config", setting, value]);
    }
    card_up(window, cx);
    view.update(cx, went_old);
    draw(window, cx);
    assert!(shows("publish", window, cx), "it's never been pushed");

    write(&folder, "new.txt", b"new\n");
    (cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| commit_files(view, 1, window, cx));
    }))
    .unwrap();
    cx.run_until_parked();
    let dialog = cx.update(|cx| modal::window(cx)).expect("the dialog is up");
    cx.simulate_keystrokes(dialog, "enter");
    cx.run_until_parked();
    assert_eq!(subject(&folder), "first", "a commit needs a message");
    cx.simulate_input(dialog, "Work");
    cx.simulate_keystrokes(dialog, "enter");
    cx.run_until_parked();
    assert_eq!(subject(&folder), "Work");
    assert!(
        cx.update(|cx| modal::window(cx)).is_none(),
        "the dialog goes once it's done"
    );

    draw(window, cx);
    let publish = VisualTestContext::from_window(window, cx).debug_bounds("publish");
    let publish = publish.expect("the card still offers to publish");
    VisualTestContext::from_window(window, cx)
        .simulate_click(publish.center(), Modifiers::default());
    draw(window, cx);
    draw(window, cx);
    assert_eq!(subject(&remote), "Work");
    assert!(!shows("publish", window, cx), "it's published");
    assert!(!shows("push", window, cx), "there's nothing to push");

    git(&folder, &["commit", "-q", "--allow-empty", "-m", "More"]);
    view.update(cx, went_old);
    draw(window, cx);
    assert!(shows("push", window, cx), "there's a commit to push");
}

/// The card reads the branch whenever its window can be seen, beside another app's too, where a
/// person watches a chat work and goes on to commit what it did. Where nobody can see the window
/// it asks the remote and GitHub nothing, and what it says of the branch stays as it was; seen
/// again, it reads the branch at once.
#[gpui_kit::test]
fn the_card_reads_the_branch_while_its_window_is_seen(cx: &mut TestAppContext) {
    let (window, view, _) = shown_chat("chat-details-seen", cx);
    in_front(window, true, cx);
    let folder = view.read_with(cx, |view, _| view.details_folder()).unwrap();
    card_up(window, cx);
    view.update(cx, went_old);
    draw(window, cx);
    assert!(
        !shows("publish", window, cx),
        "there's nowhere to publish to"
    );

    in_front(window, false, cx);
    let remote = scratch("chat-details-seen-remote");
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    git(
        &folder,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    view.update(cx, went_old);
    draw(window, cx);
    assert!(
        shows("publish", window, cx),
        "beside another app's, it reads the branch"
    );

    on_screen(window, false, cx);
    git(&folder, &["remote", "remove", "origin"]);
    view.update(cx, went_old);
    draw(window, cx);
    assert!(shows("publish", window, cx), "hidden, it reads nothing");

    on_screen(window, true, cx);
    draw(window, cx);
    assert!(
        !shows("publish", window, cx),
        "seen again, it reads the branch"
    );
}

/// The ⋯ in the pane's header, the card up, opens the menu of what the card shows: the header's
/// button keeps the press from the header's drag, not from the menu.
#[gpui_kit::test]
fn the_cards_ellipsis_in_the_header_opens_what_the_card_shows(cx: &mut TestAppContext) {
    let (window, _, _) = shown_chat("chat-details-choose", cx);
    card_up(window, cx);
    draw(window, cx);
    click(window, "chat-details-choose", cx);
    cx.run_until_parked();
    let opened = cx.read(|cx| popup::opened_from(Kind::Menu, cx));
    assert_eq!(opened, Some("chat-details-items".into()), "the menu is up");
}

/// The card's changes row asks the worktree's Editor to show what changed, in its Source
/// Control: the Editor is in a tab of its own, not beside the chat the person is in, made the
/// first time.
#[gpui_kit::test]
fn the_cards_changes_row_shows_the_changes_in_the_editor(cx: &mut TestAppContext) {
    let (window, shell, _, _) = shell_with_chat("chat-details-changes", settled("0001"), cx);
    card_up(window, cx);
    draw(window, cx);
    click(window, "chat-details-changes", cx);
    cx.run_until_parked();
    draw(window, cx);
    assert_eq!(tabs(&shell, cx).last().map(String::as_str), Some("[Editor]"));
    assert!(tabs(&shell, cx).iter().any(|tab| tab == "A chat"), "the chat's tab stays alone");
    assert_eq!(editors_asked(&shell, cx), [[Show::Changes]]);
}

/// The git of the card turned off takes what commits and what publishes off it, and leaves what
/// changed; with every part off there's no card left empty.
#[gpui_kit::test]
fn what_is_turned_off_leaves_the_rest_and_no_empty_card(cx: &mut TestAppContext) {
    let (window, view, _) = shown_chat("chat-details-hidden", cx);
    in_front(window, true, cx);
    let folder = view.read_with(cx, |view, _| view.details_folder()).unwrap();
    let remote = scratch("chat-details-hidden-remote");
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    git(&folder, &["remote", "add", "origin", remote.to_str().unwrap()]);
    card_up(window, cx);
    view.update(cx, went_old);
    draw(window, cx);
    assert!(shows("publish", window, cx) && shows("chat-details-changes", window, cx));

    let flip = |item, cx: &mut TestAppContext| {
        cx.update(|cx| settings::update(cx, |settings| settings.chat_details.flip(item)));
    };
    flip(DetailsItem::Git, cx);
    draw(window, cx);
    assert!(!shows("publish", window, cx), "its git is off");
    assert!(shows("chat-details-changes", window, cx), "what changed isn't");

    for item in DetailsItem::ALL.into_iter().filter(|item| *item != DetailsItem::Git) {
        flip(item, cx);
    }
    draw(window, cx);
    assert!(!shows("chat-details-section", window, cx), "no card is left empty");
}

/// As narrow as the sidebar goes, a line stays in its card.
#[gpui_kit::test]
fn a_line_stays_in_its_card_in_the_narrowest_sidebar(cx: &mut TestAppContext) {
    let (window, _, _) = shown_chat("chat-details-narrow", cx);
    card_up(window, cx);
    cx.update(|cx| settings::update(cx, |settings| settings.chat_details.width = Some(240.)));
    draw(window, cx);
    let mut drawn = VisualTestContext::from_window(window, cx);
    let card = drawn.debug_bounds("chat-details-card").expect("the card is up");
    let line = drawn.debug_bounds("chat-details-changes").expect("the changes show");
    assert!(line.left() >= card.left() + px(16.), "{line:?} in {card:?}");
    assert!(line.right() <= card.right() - px(16.), "{line:?} in {card:?}");
}
