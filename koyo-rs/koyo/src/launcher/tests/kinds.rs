//! The kinds a worktree or the window has one tab of: the Editor's, shown, made the first time,
//! the agent desktop's likewise, and a device's, opened on its picker.

use gpui_kit::TestAppContext;

use super::{Kind, kind, launch, shell};
use crate::model::{PaneKind, Win};
use crate::test_support::{keyboard_in, press, tabs};

#[gpui_kit::test]
fn the_editor_kind_shows_the_worktrees_one_editor_with_the_keyboard(cx: &mut TestAppContext) {
    let (window, shell, _) = shell("launcher-editor", cx);
    let (launcher_window, launcher) = launch(window, &shell, cx);
    press(launcher_window, "tab tab tab", cx);
    assert_eq!(kind(&launcher, cx), Kind::Editor);
    press(launcher_window, "enter", cx);
    cx.run_until_parked();
    assert_eq!(tabs(&shell, cx), ["[Editor]"], "the Editor took the launcher's place");
    assert!(keyboard_in(window, crate::editor::WORKBENCH, cx), "with the keyboard");

    let (launcher_window, _) = launch(window, &shell, cx);
    press(launcher_window, "tab tab tab enter", cx);
    cx.run_until_parked();
    assert_eq!(tabs(&shell, cx), ["[Editor]"], "picked again, the one is shown in its place");
    let asked = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let unit = workspace.branch(Win::Main).expect("a worktree selected");
        let editors: Vec<_> = (unit.tabs().iter().flat_map(|tab| tab.panes()))
            .filter(|pane| pane.kind() == PaneKind::Editor)
            .filter_map(|pane| pane.editor().cloned())
            .collect();
        assert_eq!(editors.len(), 1, "one Editor on the worktree");
        editors[0].read(cx).asked().len()
    });
    assert_eq!(asked, 0, "the workbench is told nothing");
}

#[gpui_kit::test]
fn the_desktop_kind_opens_the_agent_desktops_one_tab(cx: &mut TestAppContext) {
    let (window, shell, _) = shell("launcher-desktop", cx);
    let (launcher_window, launcher) = launch(window, &shell, cx);
    press(launcher_window, "tab tab tab tab", cx);
    assert_eq!(kind(&launcher, cx), Kind::Desktop);
    press(launcher_window, "enter", cx);
    cx.run_until_parked();
    assert_eq!(tabs(&shell, cx), ["[Agent desktop]"]);

    let (launcher_window, _) = launch(window, &shell, cx);
    press(launcher_window, "enter", cx);
    cx.run_until_parked();
    assert_eq!(tabs(&shell, cx), ["Agent desktop", "[New tab]"]);
    let (launcher_window, _) = launch(window, &shell, cx);
    press(launcher_window, "tab tab tab tab enter", cx);
    cx.run_until_parked();
    assert_eq!(tabs(&shell, cx), ["[Agent desktop]", "New tab"]);
}

#[gpui_kit::test]
fn the_device_kind_opens_a_device_tab_on_its_picker(cx: &mut TestAppContext) {
    let (window, shell, _) = shell("launcher-device", cx);
    let (launcher_window, launcher) = launch(window, &shell, cx);
    press(launcher_window, "tab tab tab tab tab", cx);
    assert_eq!(kind(&launcher, cx), Kind::Device);
    press(launcher_window, "enter", cx);
    cx.run_until_parked();
    assert_eq!(tabs(&shell, cx), ["[Devices]"]);
}
