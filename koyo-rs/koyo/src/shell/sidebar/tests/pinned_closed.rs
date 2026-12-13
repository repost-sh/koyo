//! A pinned page closed and opened again: ⌘⇧T opens it at the address it showed, its site's
//! icon there at once; closed, it stays pinned and goes back to the address it's pinned at.

use super::pinned::{page_of, shown};
use super::{act, chat, listed, sidebar_shell};
use crate::shell::{
    ClosePinned, CloseTab, PinnedMenu, RemovePinned, ReopenClosedTab, RepinAtCurrent,
};
use crate::test_support::{click, pin, pinned};
use gpui_kit::{AppContext as _, TestAppContext};

#[gpui_kit::test]
fn cmd_shift_t_opens_a_closed_pinned_page_again_at_the_address_it_showed(cx: &mut TestAppContext) {
    let (window, shell, _) = sidebar_shell(&["sidebar-pin-reopen"], cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.push_tab(by, chat("A chat"));
            cx.notify();
        });
    });
    let pages = ["https://a.example/", "https://b.example/"];
    let keys = pin(window, &shell, &pages, cx);
    let open = |key: u64, cx: &TestAppContext| {
        cx.read(|cx| {
            (shell.read(cx).shared.read(cx).workspace.pane(key))
                .is_some_and(|page| page.view().is_some())
        })
    };
    let view = cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace)
            .pane(keys[1])?
            .view()
            .cloned()
    });
    cx.update_window(window, |_, _, cx| {
        (view.expect("the page shown")).update(cx, |view, cx| {
            view.navigate("https://b.example/later".into(), cx);
        });
    })
    .unwrap();
    act(window, CloseTab, cx);
    assert_eq!(
        (shown(&shell, cx), open(keys[1], cx)),
        ((None, false), false)
    );
    act(window, ReopenClosedTab, cx);
    assert_eq!(
        shown(&shell, cx),
        (Some("https://b.example/later".into()), true)
    );
    assert!(open(keys[1], cx));
    assert_eq!(
        pinned(&shell, cx),
        [pages[0], "https://b.example/later"],
        "in its own tile"
    );
    let home = cx.read(|cx| {
        shell.read(cx).shared.read(cx).workspace.pinned()[1]
            .home
            .clone()
    });
    assert_eq!(home, pages[1], "pinned where it was");

    act(window, CloseTab, cx);
    click(window, "sidebar-pinned-1", cx);
    assert_eq!(
        shown(&shell, cx),
        (Some(pages[1].into()), true),
        "picked, at where it's pinned"
    );
    act(window, ReopenClosedTab, cx);
    assert_eq!(
        shown(&shell, cx),
        (Some(pages[1].into()), true),
        "open since: nothing to bring back"
    );

    act(window, CloseTab, cx);
    act(window, RemovePinned(keys[1]), cx);
    act(window, ReopenClosedTab, cx);
    assert_eq!(
        pinned(&shell, cx),
        [pages[0]],
        "a page no longer pinned stays gone"
    );
}

/// A pinned page opened again shows its site's icon at once, picked or brought back with ⌘⇧T, before
/// its page has loaded and named one.
#[gpui_kit::test]
fn a_pinned_page_opened_again_shows_its_sites_icon_at_once(cx: &mut TestAppContext) {
    let (window, shell, _) = sidebar_shell(&["sidebar-pin-icon"], cx);
    let key = pin(window, &shell, &["https://a.example/"], cx)[0];
    let icon = |cx: &TestAppContext| {
        cx.read(|cx| {
            let page = (shell.read(cx).shared.read(cx).workspace)
                .pane(key)
                .expect("the pinned page");
            (page.view().is_some(), page.favicon().is_some())
        })
    };
    let view = cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace)
            .pane(key)?
            .view()
            .cloned()
    });
    view.expect("open").update(cx, |view, cx| {
        view.pretend_page("https://a.example/", Some("https://a.example/a.ico"), cx);
    });
    cx.run_until_parked();
    assert_eq!(icon(cx), (true, true), "its own, once fetched");

    act(window, CloseTab, cx);
    assert_eq!(icon(cx), (false, true), "closed, on its tile");
    act(window, ReopenClosedTab, cx);
    assert_eq!(
        icon(cx),
        (true, true),
        "brought back, its page not loaded yet"
    );
    act(window, CloseTab, cx);
    click(window, "sidebar-pinned-0", cx);
    assert_eq!(icon(cx), (true, true), "picked, its page not loaded yet");
}

#[gpui_kit::test]
fn a_pinned_page_closed_stays_pinned_and_goes_back_to_where_its_pinned(cx: &mut TestAppContext) {
    let (window, shell, _) = sidebar_shell(&["sidebar-pin-close"], cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.push_tab(by, chat("A chat"));
            cx.notify();
        });
    });
    let pages = ["https://a.example/", "https://b.example/"];
    let keys = pin(window, &shell, &pages, cx);
    let menu =
        |key: u64, cx: &TestAppContext| cx.read(|cx| PinnedMenu::of(shell.read(cx), key, cx));
    let open = |key: u64, cx: &TestAppContext| {
        cx.read(|cx| {
            (shell.read(cx).shared.read(cx).workspace.pane(key))
                .is_some_and(|page| page.view().is_some())
        })
    };
    assert!(menu(keys[1], cx).open && !menu(keys[1], cx).strayed);

    assert_eq!(shown(&shell, cx), (Some(pages[1].into()), true));
    act(window, CloseTab, cx);
    assert_eq!(pinned(&shell, cx), pages, "still pinned");
    assert_eq!(shown(&shell, cx), (None, false), "the chat shows");
    assert!(!open(keys[1], cx) && !menu(keys[1], cx).open);
    assert_eq!(listed(&shell, cx), ["A chat"], "and no tab closed with it");
    click(window, "sidebar-pinned-1", cx);
    assert_eq!(shown(&shell, cx), (Some(pages[1].into()), true));
    assert!(page_of(window, &shell, keys[1], cx).is_some());

    let view = cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace)
            .pane(keys[0])?
            .view()
            .cloned()
    });
    let view = view.expect("the first page, open since it was pinned");
    cx.update_window(window, |_, _, cx| {
        view.update(cx, |view, cx| {
            view.navigate("https://a.example/later".into(), cx);
        });
    })
    .unwrap();
    assert_eq!(pinned(&shell, cx)[0], "https://a.example/later");
    assert!(menu(keys[0], cx).strayed);
    act(window, ClosePinned(keys[0]), cx);
    assert_eq!(pinned(&shell, cx), pages);
    assert!(!open(keys[0], cx));
    assert!(shown(&shell, cx).1, "the other pinned page stays shown");

    click(window, "sidebar-pinned-0", cx);
    let view = cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace)
            .pane(keys[0])?
            .view()
            .cloned()
    });
    cx.update_window(window, |_, _, cx| {
        (view.expect("opened again")).update(cx, |view, cx| {
            view.navigate("https://a.example/new".into(), cx);
        });
    })
    .unwrap();
    act(window, RepinAtCurrent(keys[0]), cx);
    let home = cx.read(|cx| {
        shell.read(cx).shared.read(cx).workspace.pinned()[0]
            .home
            .clone()
    });
    assert_eq!(home, "https://a.example/new");
    assert!(!menu(keys[0], cx).strayed);
    act(window, ClosePinned(keys[0]), cx);
    assert_eq!(pinned(&shell, cx)[0], "https://a.example/new");
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.repin_at(keys[0], "https://a.example/edited".into(), cx);
        });
    });
    assert_eq!(pinned(&shell, cx)[0], "https://a.example/edited");

    act(window, RemovePinned(keys[0]), cx);
    assert_eq!(pinned(&shell, cx), [pages[1]]);
    assert!(cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace)
            .pane(keys[0])
            .is_none()
    }));
}
