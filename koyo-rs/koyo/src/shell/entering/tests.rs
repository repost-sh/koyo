//! Where the person is: a press or, while focus follows the mouse, the pointer puts them in a pane
//! of a split or in the Changes or Files panel, and puts them in nothing while it's off.

use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    AppContext as _, Bounds, DevicePixels, Entity, PlatformSurfaceAttachment, Point, Result,
    TestAppContext, point, px,
};

use super::Over;
use crate::files::tests::{checkout, shell_showing};
use crate::right_panel::{ShowFiles, ToggleChanges, View};
use crate::shell::CloseTab;
use crate::settings;
use crate::shell::Shell;
use crate::test_support::{act, center_of, click, draw, drawn, hover, keyboard_in, shell_on_chat};
use crate::workspace_service::stand_in::until;

/// The pane the person is in, of the tab shown.
fn current(shell: &Entity<Shell>, cx: &TestAppContext) -> u64 {
    shell.read_with(cx, |shell, _| shell.workspace.tab_shown().expect("a tab is shown").current().id)
}

#[gpui_kit::test]
fn with_focus_following_the_mouse_the_pointer_over_a_pane_puts_the_person_in_it(
    cx: &mut TestAppContext,
) {
    let (window, shell) = shell_on_chat("split-focus-follows", cx);
    let chat = current(&shell, cx);
    draw(window, cx);
    click(window, format!("pane-split-right-{chat}"), cx);
    let beside = current(&shell, cx);
    assert_ne!(beside, chat, "the person is in the new pane");
    let over_chat = center_of(window, format!("pane-{chat}"), cx);

    cx.update(|cx| settings::update(cx, |settings| settings.focus_follows_mouse = false));
    draw(window, cx);
    hover(window, over_chat, cx);
    draw(window, cx);
    assert_eq!(current(&shell, cx), beside, "off, the pointer moves nobody");

    cx.update(|cx| settings::update(cx, |settings| settings.focus_follows_mouse = true));
    draw(window, cx);
    hover(window, over_chat + point(px(1.), px(1.)), cx);
    draw(window, cx);
    assert_eq!(current(&shell, cx), chat, "on, the person is in the pane the pointer is over");
}

/// Where a native view lies, as a page's does over its pane: all a test's window has of one.
#[derive(Default)]
struct Place(Cell<Bounds<DevicePixels>>);

impl PlatformSurfaceAttachment for Place {
    fn set_bounds(&self, bounds: Bounds<DevicePixels>) -> Result<()> {
        self.0.set(bounds);
        Ok(())
    }

    fn bounds(&self) -> Bounds<DevicePixels> {
        self.0.get()
    }

    fn set_parent_origin(&self, _: Point<DevicePixels>) -> Result<()> {
        Ok(())
    }

    fn set_visible(&self, _: bool) -> Result<()> {
        Ok(())
    }

    fn platform_handle(&self) -> Result<Box<dyn Any>> {
        Ok(Box::new(()))
    }
}

/// A native view over a pane, as a page is, keeps the pointer's moves from what GPUI draws
/// beneath it, and the person comes into that pane all the same.
#[gpui_kit::test]
fn with_focus_following_the_mouse_the_pointer_over_a_native_view_puts_the_person_in_its_pane(
    cx: &mut TestAppContext,
) {
    let (window, shell) = shell_on_chat("split-follows-native", cx);
    cx.update(|cx| settings::update(cx, |settings| settings.focus_follows_mouse = true));
    let chat = current(&shell, cx);
    draw(window, cx);
    click(window, format!("pane-split-right-{chat}"), cx);
    let beside = current(&shell, cx);
    hover(window, center_of(window, format!("pane-{chat}"), cx), cx);
    draw(window, cx);
    assert_eq!(current(&shell, cx), chat, "the person is in the chat");

    let pane = drawn(window, format!("pane-{beside}"), cx).expect("the pane beside is drawn");
    let _view = cx
        .update_window(window, |_, window, _| {
            let composition = window.enable_window_composition().expect("a composition");
            let view = composition.create_external_gpu_surface(Rc::<Place>::default());
            let view = view.expect("a native surface");
            let place = view.platform_surface().expect("the surface's place");
            place.set_bounds(pane.to_device_pixels(window.scale_factor())).expect("placed");
            view
        })
        .expect("the window is open");
    hover(window, pane.center(), cx);
    draw(window, cx);
    assert_eq!(current(&shell, cx), beside, "over the native view, the person is in its pane");
}

#[gpui_kit::test]
fn the_pointer_over_the_files_panel_puts_the_person_in_it_and_back_over_the_pane_in_the_pane(
    cx: &mut TestAppContext,
) {
    let (window, shell) = shell_on_chat("entering-panel", cx);
    let chat = current(&shell, cx);
    act(window, ShowFiles, cx);
    let is_in = |over: Over, cx: &TestAppContext| shell.read_with(cx, |shell, _| shell.is_in(over));
    assert!(shell.read_with(cx, |shell, _| shell.right_panel.shows(View::Files)));
    assert!(is_in(Over::Panel, cx), "opened, the panel has the person");
    assert!(!is_in(Over::Pane(chat), cx));

    hover(window, center_of(window, format!("pane-{chat}"), cx), cx);
    draw(window, cx);
    assert!(is_in(Over::Pane(chat), cx), "over the pane, the person is in it");
    assert!(!is_in(Over::Panel, cx));

    hover(window, center_of(window, "right-panel-island", cx), cx);
    draw(window, cx);
    assert!(is_in(Over::Panel, cx), "over the panel, the person is in it again");
}

/// While focus follows the mouse, the pointer coming over the Files panel, and over the Changes
/// panel, gives its list the keyboard, each taking keys of its own; back over the pane, the list
/// has it no more.
#[gpui_kit::test]
fn with_focus_following_the_mouse_the_pointer_over_the_files_or_changes_panel_gives_it_the_keyboard(
    cx: &mut TestAppContext,
) {
    let root = checkout("entering-panel-keys");
    let (window, shell, _) = shell_showing(&root, cx);
    let pane = current(&shell, cx);
    let over_the_pane_then_the_panel = |keys: &str, cx: &mut TestAppContext| {
        draw(window, cx);
        hover(window, center_of(window, format!("pane-{pane}"), cx), cx);
        assert!(!keyboard_in(window, keys, cx), "{keys}: over the pane, the panel has no keyboard");
        hover(window, center_of(window, "right-panel-island", cx), cx);
        assert!(keyboard_in(window, keys, cx), "{keys}: over the panel, it has the keyboard");
    };
    over_the_pane_then_the_panel("FilesTree", cx);

    act(window, ToggleChanges, cx);
    until(cx, "the changes read", |cx| {
        shell.read_with(cx, |shell, cx| {
            let checkout = shell.right_panel.checkout().map(|checkout| checkout.read(cx));
            checkout.is_some_and(|checkout| !checkout.is_loading() && !checkout.files().is_empty())
        })
    });
    over_the_pane_then_the_panel("ChangesFiles", cx);
    let _ = std::fs::remove_dir_all(root);
}

/// ⌘W in the Files panel closes the panel, not the tab, and the person is in the pane again.
#[gpui_kit::test]
fn cmd_w_in_the_files_panel_closes_the_panel_and_leaves_the_tab(cx: &mut TestAppContext) {
    let (window, shell) = shell_on_chat("entering-panel-close", cx);
    let chat = current(&shell, cx);
    act(window, ShowFiles, cx);
    let is_in = |over: Over, cx: &TestAppContext| shell.read_with(cx, |shell, _| shell.is_in(over));
    assert!(is_in(Over::Panel, cx));

    act(window, CloseTab, cx);
    draw(window, cx);
    assert!(!shell.read_with(cx, |shell, _| shell.right_panel.shows(View::Files)), "the panel closed");
    assert_eq!(current(&shell, cx), chat, "the tab stays");
    assert!(is_in(Over::Pane(chat), cx), "the person is in the pane again");
}
