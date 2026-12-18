//! The checkout's one Editor: every file opened on a checkout goes to the same Editor pane,
//! another checkout gets its own; ⌘⇧E and the buttons in a chat's header show it, Changes asking
//! it for what changed; asked for in a chat it's beside that chat, anywhere else in a tab of
//! its own.

use std::path::Path;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};

use crate::browser::EditorView;
use crate::editor::{Place, Show, WORKBENCH};
use crate::model::{NewPane, PaneKind};
use crate::shell::Shell;
use crate::test_support::{
    click, draw, editors_asked, keyboard_in, press, repo, select, shell_on_chat, shell_with, tabs,
    with_shell,
};

/// The Editor's panes on the checkout at `root`, by their ids.
fn editors_on(shell: &Entity<Shell>, root: &Path, cx: &TestAppContext) -> Vec<u64> {
    cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let Some((project, branch)) = workspace.unit_at(&crate::place::Seat::here(root)) else {
            return Vec::new();
        };
        let unit = &workspace.projects[project].branches[branch];
        (unit.tabs().iter().flat_map(|tab| tab.panes()))
            .filter(|pane| pane.kind() == PaneKind::Editor)
            .map(|pane| pane.id)
            .collect()
    })
}

/// The view of the Editor pane `id`.
fn view_of(shell: &Entity<Shell>, id: u64, cx: &TestAppContext) -> Entity<EditorView> {
    cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let (at, _) = workspace.find_pane(|pane| pane.id == id)?;
        let tab = workspace.tab(at)?;
        tab.panes().into_iter().find(|pane| pane.id == id)?.editor().cloned()
    })
    .expect("the Editor's view")
}

/// Opens `path` on the selected checkout as a link does, with the keyboard.
fn open(window: AnyWindowHandle, shell: &Entity<Shell>, path: &str, cx: &mut TestAppContext) {
    with_shell(window, shell, cx, |shell, window, cx| {
        shell.open_file(Place::file(path), true, window, cx);
    });
    draw(window, cx);
}

#[gpui_kit::test]
fn the_files_of_a_checkout_share_its_one_editor_and_another_checkout_has_its_own(
    cx: &mut TestAppContext,
) {
    let files = [("README.md", "hi\n"), ("src/lib.rs", "pub fn a() {}\n")];
    let (one, two) = (repo("editor-one", &files), repo("editor-two", &files));
    let (window, shell) = shell_with(&[&one, &two], cx);
    select(&shell, &one, cx);
    open(window, &shell, "README.md", cx);
    open(window, &shell, "src/lib.rs", cx);
    let ones = editors_on(&shell, &one, cx);
    assert_eq!(ones.len(), 1, "one Editor on the checkout: {:?}", tabs(&shell, cx));
    let view = view_of(&shell, ones[0], cx);
    let asked = cx.read(|cx| view.read(cx).asked().to_vec());
    let file = |path: &str| Show::File(Place::file(path));
    assert_eq!(asked, [file("README.md"), file("src/lib.rs")]);

    select(&shell, &two, cx);
    open(window, &shell, "README.md", cx);
    let twos = editors_on(&shell, &two, cx);
    assert_eq!(twos.len(), 1);
    assert_ne!(twos, ones, "the other checkout's Editor is its own");
    let view = view_of(&shell, twos[0], cx);
    let folder = cx.read(|cx| view.read(cx).folder().to_owned());
    assert_eq!(folder, two, "on the other checkout's folder");
    assert_eq!(editors_on(&shell, &one, cx), ones, "the first's stays as it was");
    for root in [one, two] {
        let _ = std::fs::remove_dir_all(root);
    }
}

/// ⌘⇧E shows the selected checkout's Editor with the keyboard, and asks the workbench
/// nothing: with the person in no chat, in a tab of its own; and from a chat, the one the
/// checkout has comes beside that chat, at its right in its tab.
#[gpui_kit::test]
fn cmd_shift_e_shows_the_checkouts_one_editor_beside_the_chat_its_asked_in(
    cx: &mut TestAppContext,
) {
    let root = repo("editor-show", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    draw(window, cx);
    press(window, "cmd-shift-e", cx);
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["[Editor]"], "in a tab of its own");
    assert!(keyboard_in(window, WORKBENCH, cx), "the Editor has the keyboard");
    let made = editors_on(&shell, &root, cx);

    shell.update(cx, |shell, cx| shell.new_tab(NewPane::Chat, cx));
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["Editor", "[New chat]"]);
    press(window, "cmd-shift-e", cx);
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["[New chat|Editor]"], "beside the chat");
    assert_eq!(editors_on(&shell, &root, cx), made, "the one the checkout has");
    assert!(keyboard_in(window, WORKBENCH, cx), "the Editor has the keyboard");
    assert_eq!(editors_asked(&shell, cx), [Vec::<Show>::new()], "the workbench told nothing");
    let _ = std::fs::remove_dir_all(root);
}

/// The Changes button in a chat's header asks the worktree's Editor to show what changed, in its
/// Source Control; the Editor is beside the chat, and takes the keyboard.
#[gpui_kit::test]
fn the_changes_button_shows_the_changes_in_the_editor_beside_the_chat(cx: &mut TestAppContext) {
    let (window, shell) = shell_on_chat("editor-changes-button", cx);
    click(window, "show-changes-0-0", cx);
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["[New chat|Editor]"]);
    assert_eq!(editors_asked(&shell, cx), [[Show::Changes]]);
    assert!(keyboard_in(window, WORKBENCH, cx), "the Editor has the keyboard");
}

/// The Editor button in a chat's header shows the worktree's Editor as it is beside the chat,
/// with the keyboard; pressed again from the chat, it's the same one where it is.
#[gpui_kit::test]
fn the_editor_button_shows_the_editor_beside_the_chat(cx: &mut TestAppContext) {
    let (window, shell) = shell_on_chat("editor-button", cx);
    click(window, "show-editor-0-0", cx);
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["[New chat|Editor]"]);
    assert_eq!(editors_asked(&shell, cx), [Vec::<Show>::new()], "the workbench told nothing");
    assert!(keyboard_in(window, WORKBENCH, cx), "the Editor has the keyboard");

    click(window, "show-editor-0-0", cx);
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["[New chat|Editor]"], "the one beside it already");
    assert!(keyboard_in(window, WORKBENCH, cx));
}

/// A file opened from a chat, as a link in it does, is in the Editor beside that chat.
#[gpui_kit::test]
fn a_file_opened_in_a_chat_is_in_the_editor_beside_it(cx: &mut TestAppContext) {
    let (window, shell) = shell_on_chat("editor-link-in-chat", cx);
    open(window, &shell, "README.md", cx);
    assert_eq!(tabs(&shell, cx), ["[New chat|Editor]"]);
    assert_eq!(editors_asked(&shell, cx), [[Show::File(Place::file("README.md"))]]);
}
