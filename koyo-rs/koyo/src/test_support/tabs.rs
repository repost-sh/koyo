//! What the shell's tests start from and look at: the shell changed
//! in its window, the tabs as they're shown, a dialog on screen, modifier keys let go, a chat
//! opened as a person opens one, and what the selected checkout's Editor was asked to show.

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, Modifiers, TestAppContext,
    VisualTestContext, Window,
};

use super::press;
use crate::editor::Show;
use crate::model::PaneKind;
use crate::modal;
use crate::shell::Shell;

/// Changes `shell` in its `window`.
pub fn with_shell(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    cx: &mut TestAppContext,
    change: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
) {
    (cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| change(shell, window, cx));
    }))
    .unwrap();
}

/// The tabs open on the selected checkout, each by its panes' titles joined with `|`, the one
/// shown in brackets.
pub fn tabs(shell: &Entity<Shell>, cx: &TestAppContext) -> Vec<String> {
    cx.read(|cx| {
        let shell = shell.read(cx);
        let Some(unit) = shell.shared.read(cx).workspace.branch(shell.win) else {
            return Vec::new();
        };
        (unit.tabs().iter().enumerate())
            .map(|(at, tab)| {
                let panes: Vec<String> = (tab.panes().into_iter())
                    .map(|pane| pane.title.to_string())
                    .collect();
                let name = panes.join("|");
                if Some(at) == unit.shown(shell.win) {
                    format!("[{name}]")
                } else {
                    name
                }
            })
            .collect()
    })
}

/// Lets go, in `window`, of every modifier key held: ⌃ after ⌃⇥, say.
pub fn let_go_of_modifiers(window: AnyWindowHandle, cx: &mut TestAppContext) {
    VisualTestContext::from_window(window, cx).simulate_modifiers_change(Modifiers::none());
    cx.run_until_parked();
}

/// Opens a new chat in `window` as a person does: ⌘T, Tab to a chat in the launcher pane, Enter.
pub fn new_chat(window: AnyWindowHandle, cx: &mut TestAppContext) {
    press(window, "cmd-t", cx);
    cx.run_until_parked();
    press(window, "tab enter", cx);
    cx.run_until_parked();
}

/// The dialog on screen, if one is and it shows a `T`: its window and the `T`.
pub fn dialog<T: 'static>(cx: &mut TestAppContext) -> Option<(AnyWindowHandle, Entity<T>)> {
    cx.read(|cx| Some((modal::window(cx)?, modal::current::<T>(cx)?)))
}

/// The Editors on the selected checkout, each by what it was asked to show; an Editor with no
/// view yet was asked nothing.
pub fn editors_asked(shell: &Entity<Shell>, cx: &TestAppContext) -> Vec<Vec<Show>> {
    cx.read(|cx| {
        let shell = shell.read(cx);
        let Some(unit) = shell.shared.read(cx).workspace.branch(shell.win) else {
            return Vec::new();
        };
        (unit.tabs().iter().flat_map(|tab| tab.panes()))
            .filter(|pane| pane.kind() == PaneKind::Editor)
            .map(|pane| pane.editor().map_or_else(Vec::new, |view| view.read(cx).asked().to_vec()))
            .collect()
    })
}
