//! What the address bar says of what's shown, and what a click on it or ⌘L does: in a launcher
//! pane its field takes the keyboard; it and the page controls follow the pane the person is in.

use super::{said, sidebar_shell};
use crate::browser::profiles::By;
use crate::launcher::Launcher;
use crate::model::Win;
use crate::model::tests::chat;
use crate::model::{Browser, Content, Edge, Pane, Tab, Unloaded};
use crate::navigation::SettingsPage;
use crate::shell::Shell;
use crate::test_support::{
    click_pane, dialog, draw, keyboard_at_window, keyboard_in, open_page, tabs, terminal_pane,
};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext,
};

#[gpui_kit::test]
fn the_address_bar_says_what_is_shown(cx: &mut TestAppContext) {
    let (window, shell, _) = sidebar_shell(&["sidebar-address"], cx);
    assert_eq!(
        said(&shell, cx),
        "Search or enter address",
        "in the launcher pane of a branch with no tab"
    );
    let unloaded = Unloaded {
        address: "https://www.example.com/docs?page=2".into(),
        favicon: None,
        restored: true,
        session: koyo_browser_ipc::Session::default(),
    };
    let page = Pane {
        title: "Example".into(),
        ..Pane::of(Content::Browser(Browser::waiting(unloaded, By::Person)))
    };
    let shown = [
        (Tab::Single(page), "example.com"),
        (chat("Plan the release"), "Plan the release"),
        (
            Tab::Single(Pane {
                title: "zsh".into(),
                ..terminal_pane("term_1")
            }),
            "zsh",
        ),
        (Tab::Single(Pane::of(Content::Editor(None))), "Editor"),
        (
            Tab::Single(Pane::of_unopened_viewer("/src/app/shot.png".into())),
            "shot.png",
        ),
    ];
    for (tab, expected) in shown {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                shared.workspace.push_tab(by, tab);
                cx.notify();
            });
        });
        assert_eq!(said(&shell, cx), expected);
    }
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.open_settings_page(shell.win, Some(SettingsPage::General), cx);
        });
    });
    draw(window, cx);
    assert_eq!(said(&shell, cx), "Settings");
}

/// Clicks the address bar: the launcher it opened, if it opened one, dismissed again.
fn click_address(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    draw(window, cx);
    let mut vcx = VisualTestContext::from_window(window, cx);
    let at = vcx
        .debug_bounds("sidebar-address")
        .expect("the bar")
        .center();
    vcx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    let Some((launcher, _)) = dialog::<Launcher>(cx) else {
        return false;
    };
    crate::test_support::press(launcher, "escape", cx);
    cx.run_until_parked();
    true
}

/// Gives the window itself the keyboard, as a press on the sidebar's background does.
fn keyboard_to_window(window: AnyWindowHandle, shell: &Entity<Shell>, cx: &mut TestAppContext) {
    (cx.update_window(window, |_, window, cx| {
        let focus = shell.read(cx).focus.clone();
        window.focus(&focus, cx);
    }))
    .unwrap();
    assert!(keyboard_at_window(window, shell, cx));
}

/// In a branch's launcher pane, a click on the address bar gives its field the keyboard and
/// opens nothing; on a chat it does nothing, and on a page it opens the launcher on the page.
#[gpui_kit::test]
fn in_a_launcher_pane_a_click_on_the_address_bar_gives_its_field_the_keyboard(
    cx: &mut TestAppContext,
) {
    let (window, shell, _) = sidebar_shell(&["sidebar-address-click"], cx);
    assert_eq!(
        tabs(&shell, cx),
        ["[New Tab]"],
        "a branch with no tab shows a launcher pane"
    );
    keyboard_to_window(window, &shell, cx);

    assert!(!click_address(window, cx), "no launcher over the window");
    assert_eq!(tabs(&shell, cx).len(), 1, "nor a tab");
    assert!(
        keyboard_in(window, "Launcher", cx),
        "the launcher pane's field has the keyboard"
    );

    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.push_tab(by, chat("Plan the release"));
            cx.notify();
        });
    });
    assert_eq!(
        tabs(&shell, cx),
        ["[Plan the release]"],
        "in the launcher pane's place"
    );
    assert!(!click_address(window, cx), "a chat has no address");
    assert_eq!(
        tabs(&shell, cx).len(),
        1,
        "a click on a chat's bar opened a tab"
    );
    open_page(window, &shell, Some("https://example.com/"), cx);
    assert!(click_address(window, cx), "a page's address, to change");
    assert_eq!(tabs(&shell, cx).len(), 2);
}

#[gpui_kit::test]
fn in_a_launcher_pane_cmd_l_gives_its_field_the_keyboard(cx: &mut TestAppContext) {
    let (window, shell, _) = sidebar_shell(&["sidebar-address-cmd-l"], cx);
    keyboard_to_window(window, &shell, cx);
    crate::test_support::press(window, "cmd-l", cx);
    cx.run_until_parked();
    assert!(
        dialog::<Launcher>(cx).is_none(),
        "no launcher over the window"
    );
    assert_eq!(tabs(&shell, cx), ["[New Tab]"], "nor a page opened");
    assert!(
        keyboard_in(window, "Launcher", cx),
        "the launcher pane's field has the keyboard"
    );
}

#[gpui_kit::test]
fn the_address_bar_and_the_page_controls_follow_the_pane_the_person_is_in(cx: &mut TestAppContext) {
    let (window, shell, _) = sidebar_shell(&["sidebar-address-split"], cx);
    let said = |cx: &TestAppContext| said(&shell, cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.push_tab(by, chat("Plan the release"));
            cx.notify();
        });
    });
    let chat = cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace)
            .tab_shown(Win::Main)
            .map(|tab| tab.first().id)
    });
    let chat = chat.expect("the chat's pane");
    let docs = open_page(window, &shell, Some("https://www.example.com/docs"), cx);
    let app = open_page(window, &shell, Some("http://localhost:3000/"), cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let unit = shared.workspace.branch_mut(by).unwrap();
            assert!(unit.drop_tab(Win::Main, 1, chat, Edge::Right));
            assert!(unit.drop_tab(Win::Main, 1, docs, Edge::Right));
            cx.notify();
        });
    });
    draw(window, cx);
    let page = |cx: &TestAppContext| {
        cx.read(|cx| {
            ((shell.read(cx).shared.read(cx)).shown_page(shell.read(cx).win))
                .map(|page| page.read(cx).address())
        })
    };
    let click = |pane: u64, cx: &mut TestAppContext| click_pane(window, pane, cx);
    click(app, cx);
    assert_eq!(said(cx), "localhost:3000");
    assert_eq!(page(cx).as_deref(), Some("http://localhost:3000/"));
    click(docs, cx);
    assert_eq!(said(cx), "example.com");
    assert_eq!(page(cx).as_deref(), Some("https://www.example.com/docs"));
    click(chat, cx);
    assert_eq!(said(cx), "Plan the release");
    assert_eq!(page(cx).as_deref(), Some("https://www.example.com/docs"));
    click(app, cx);
    cx.update_window(window, |_, window, cx| {
        let root = shell.read(cx).focus.clone();
        window.focus(&root, cx);
    })
    .unwrap();
    assert_eq!(said(cx), "localhost:3000");
    let focused = cx.update_window(window, |_, window, cx| {
        (shell.read(cx).shared.read(cx)).focused_pane(shell.read(cx).win, window, cx)
    });
    assert_eq!(focused.unwrap(), Some(app), "as app control reports it");
}
