//! A chat's details card in the window's right sidebar (`shell/chat_details.rs`): beside the
//! panes of a checkout's tab that holds a chat, while it's open, the chat's own pane all the
//! chat's; on the card of the chat the person is in, or was last in; and sized by its left edge.

use gpui_kit::{
    AnyWindowHandle, Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    TestAppContext, VisualTestContext, point, px,
};

use super::drawing::{card_open, card_up, shown_chat, shows};
use crate::model::NewPane;
use crate::settings::{self, ChatWidth};
use crate::shell::Shell;
use crate::test_support::{center_of, click, drag, draw, move_held, shell_on_chat};

const SIDEBAR: &str = "chat-details-sidebar";
const EDGE: &str = "chat-details-resize";
/// The glass between two islands.
const GUTTER: f32 = 8.;

fn bounds_of(
    window: AnyWindowHandle,
    what: &'static str,
    cx: &mut TestAppContext,
) -> Bounds<Pixels> {
    let bounds = VisualTestContext::from_window(window, cx).debug_bounds(what);
    bounds.unwrap_or_else(|| panic!("{what} is drawn"))
}

fn near(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() < px(0.5)
}

/// The sidebar's width as settings keep it.
fn kept(cx: &mut TestAppContext) -> Option<f32> {
    cx.update(|cx| settings::get(cx).chat_details.width)
}

/// The pane the person is in, and the chat whose card the sidebar is on.
fn in_and_detailed(shell: &Entity<Shell>, cx: &TestAppContext) -> (u64, Option<u64>) {
    shell.read_with(cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        let current = workspace
            .tab_shown(shell.win)
            .expect("a tab is shown")
            .current()
            .id;
        (current, shell.chat_detailed(cx))
    })
}

fn double_click(window: AnyWindowHandle, what: &'static str, cx: &mut TestAppContext) {
    let at = center_of(window, what, cx);
    let modifiers = Modifiers::default();
    let cx = &mut VisualTestContext::from_window(window, cx);
    for click_count in [1, 2] {
        cx.simulate_event(MouseDownEvent {
            position: at,
            button: MouseButton::Left,
            modifiers,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position: at,
            button: MouseButton::Left,
            modifiers,
            click_count,
        });
    }
}

/// Open, the card is an island of its own right of the chat's pane, a gutter between them, and
/// the chat fills its pane to the edge: nothing of the card is in it. Closed, the pane has the
/// room. A tab with no chat, and the Settings tab, have no sidebar.
#[gpui_kit::test]
fn the_card_is_beside_the_panes_of_a_tab_with_a_chat_while_its_open(cx: &mut TestAppContext) {
    let (window, shell, _, _) = super::drawing::shell_with_chat(
        "chat-sidebar-beside",
        super::drawing::settled("0001"),
        cx,
    );
    cx.update(|cx| settings::update(cx, |settings| settings.chat_width = ChatWidth::Full));
    card_up(window, cx);
    draw(window, cx);
    let (pane, sidebar) = (bounds_of(window, "chat", cx), bounds_of(window, SIDEBAR, cx));
    assert!(shows("chat-details-card", window, cx), "the card is in it");
    assert!(near(sidebar.left(), pane.right() + px(GUTTER + 1.)), "{sidebar:?} beside {pane:?}");
    assert!(near(sidebar.size.width, px(307.5)), "it comes 307.5 wide: {sidebar:?}");
    let column = bounds_of(window, "chat-row-0", cx);
    assert!(
        near(column.left(), pane.left()) && near(column.right(), pane.right()),
        "the chat's column is as wide as its pane: {column:?} in {pane:?}"
    );

    cx.simulate_keystrokes(window, "cmd-shift-b");
    draw(window, cx);
    assert!(!card_open(cx) && !shows(SIDEBAR, window, cx), "closed, it's gone");
    let alone = bounds_of(window, "chat", cx);
    assert!(
        near(alone.right(), sidebar.right() - px(1.)),
        "and the pane has its room: {alone:?}, the sidebar was {sidebar:?}"
    );

    cx.simulate_keystrokes(window, "cmd-shift-b");
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(by, NewPane::Launcher);
            cx.notify();
        });
    });
    draw(window, cx);
    assert!(card_open(cx) && !shows(SIDEBAR, window, cx), "a tab with no chat has none");

    shell.update(cx, |shell, cx| {
        let by = shell.win;
        (shell.shared).update(cx, |shared, cx| shared.open_settings_page(by, None, cx));
    });
    draw(window, cx);
    assert!(!shows(SIDEBAR, window, cx), "nor has the Settings tab");
}

/// In a split, the sidebar is on the card of the chat the person is in; from a pane that's no
/// chat's it stays on the chat they were last in, and a press in the sidebar leaves them where
/// they are.
#[gpui_kit::test]
fn the_sidebar_is_on_the_chat_the_person_is_in_or_was_last_in(cx: &mut TestAppContext) {
    let (window, shell) = shell_on_chat("chat-sidebar-follows", cx);
    card_up(window, cx);
    draw(window, cx);
    let (first, detailed) = in_and_detailed(&shell, cx);
    assert_eq!(detailed, Some(first), "the tab's one chat");

    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(by, NewPane::Chat);
            let unit = shared.workspace.branch_mut(by).expect("a checkout");
            assert!(
                unit.join_tabs(by, 1, 0, true),
                "the new chat beside the first"
            );
            cx.notify();
        });
    });
    draw(window, cx);
    let second = shell.read_with(cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        let panes = workspace.tab_shown(shell.win).expect("the split").panes();
        panes.last().expect("its second pane").id
    });
    for chat in [second, first, second] {
        shell.update(cx, |shell, cx| shell.enter_pane(chat, cx));
        draw(window, cx);
        assert_eq!(in_and_detailed(&shell, cx), (chat, Some(chat)), "on the chat they're in");
        assert!(shows(SIDEBAR, window, cx));
    }

    click(window, format!("pane-split-right-{second}"), cx);
    let (launcher, detailed) = in_and_detailed(&shell, cx);
    assert!(launcher != first && launcher != second, "the person is in the launcher beside it");
    assert_eq!(detailed, Some(second), "the card of the chat they were last in stays");
    assert!(shows(SIDEBAR, window, cx));

    click(window, SIDEBAR, cx);
    assert_eq!(
        in_and_detailed(&shell, cx),
        (launcher, Some(second)),
        "a press in the sidebar moves no one"
    );
}

#[gpui_kit::test]
fn the_sidebars_edge_widens_it_as_it_goes_and_is_kept_once_let_go(cx: &mut TestAppContext) {
    let (window, _, _) = shown_chat("chat-sidebar-resize", cx);
    card_up(window, cx);
    draw(window, cx);
    let at = center_of(window, EDGE, cx);
    let before = bounds_of(window, SIDEBAR, cx);

    let none = Modifiers::default();
    VisualTestContext::from_window(window, cx).simulate_mouse_down(at, MouseButton::Left, none);
    for step in 1..=6 {
        move_held(window, at - point(px(10. * step as f32), px(0.)), cx);
    }
    draw(window, cx);
    let dragged = bounds_of(window, SIDEBAR, cx);
    assert!(near(dragged.size.width, px(367.5)), "{:?}", dragged.size);
    assert!(near(dragged.right(), before.right()), "its right stays put");
    assert_eq!(kept(cx), None, "nothing's kept mid-drag");

    let to = at - point(px(60.), px(0.));
    VisualTestContext::from_window(window, cx).simulate_mouse_up(to, MouseButton::Left, none);
    draw(window, cx);
    assert_eq!(kept(cx), Some(367.5));
    assert!(near(bounds_of(window, SIDEBAR, cx).size.width, px(367.5)));
}

/// The sidebar is kept between 240 and 640 points wide, and to what leaves the panes beside it
/// 480; a double click on its edge puts it back as wide as it comes.
#[gpui_kit::test]
fn the_sidebar_is_kept_within_its_limits_and_a_double_click_puts_it_back(
    cx: &mut TestAppContext,
) {
    let (window, _, _) = shown_chat("chat-sidebar-limits", cx);
    card_up(window, cx);
    draw(window, cx);
    let from = center_of(window, EDGE, cx);
    drag(window, from, from + point(px(200.), px(0.)), cx);
    draw(window, cx);
    assert!(near(bounds_of(window, SIDEBAR, cx).size.width, px(240.)), "the narrowest");
    assert_eq!(kept(cx), Some(240.));

    let from = center_of(window, EDGE, cx);
    drag(window, from, from - point(px(2000.), px(0.)), cx);
    draw(window, cx);
    let (widest, pane) = (bounds_of(window, SIDEBAR, cx), bounds_of(window, "chat", cx));
    assert!(widest.size.width > px(367.5) && widest.size.width <= px(640.), "{widest:?}");
    assert!(
        pane.size.width + px(2.) >= px(480.),
        "the panes keep their room, the chat's inside its hairline: {pane:?}"
    );
    assert_eq!(kept(cx), Some(widest.size.width.as_f32()));

    double_click(window, EDGE, cx);
    draw(window, cx);
    assert_eq!(kept(cx), None, "the width's back");
    assert!(near(bounds_of(window, SIDEBAR, cx).size.width, px(307.5)));
}

/// The sidebar has a header as a pane has, as wide as it is and over the card's parts, and the
/// button at its right closes the sidebar.
#[gpui_kit::test]
fn the_sidebar_has_a_header_whose_button_closes_it(cx: &mut TestAppContext) {
    let (window, _shell) = shell_on_chat("chat-sidebar-header", cx);
    draw(window, cx);
    let sidebar = bounds_of(window, SIDEBAR, cx);
    let bar = bounds_of(window, "chat-details-bar", cx);
    assert!(bar.top() - sidebar.top() < px(2.), "at its top: {bar:?} in {sidebar:?}");
    assert!(bar.size.width > sidebar.size.width - px(4.), "as wide as it is: {bar:?}");
    let close = bounds_of(window, "chat-details-close", cx);
    assert!(close.right() > bar.right() - px(40.), "its button at its right: {close:?}");

    click(window, "chat-details-close", cx);
    draw(window, cx);
    assert!(!cx.update(|cx| settings::get(cx).chat_details.open), "closed");
    let gone = VisualTestContext::from_window(window, cx).debug_bounds(SIDEBAR);
    assert!(gone.is_none(), "no sidebar");
}
