//! Pages asked in turn, each before the next: a split's as its pane closes, a tab's, a removed
//! project's, the window's as it closes and the app's as it quits, waiting for an answer asked
//! already, and holding nothing up for a page gone meanwhile.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use koyo_app_api::ops::browser::{DialogAction, DialogKind};
use koyo_browser_ipc::{AppRequest, HostEvent};

use super::{asked_of, asks_to_leave, host_pane, in_dialog, may_leave};
use crate::browser::agent::{Actor, Unanswered};
use crate::browser::{BrowserView, FakeHost};
use crate::model::{Pane, PaneKind, Tab, Win};
use crate::projects::RemoveProject;
use crate::shell::{CloseTab, Shell};
use crate::test_support::{act, draw, open_page_view, shell_on};

/// A tab of the selected checkout with a page at `a` beside a page at `b`, shown and drawn: its
/// two pages.
pub(super) fn two_pages(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    (a, b): (&str, &str),
    cx: &mut TestAppContext,
) -> [Entity<BrowserView>; 2] {
    let pages = cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            let project = (shell.shared.read(cx).workspace)
                .project(shell.win)
                .expect("a project")
                .key
                .clone();
            let pages =
                [a, b].map(|url| shell.browser_view(url.into(), Some(&project), window, cx));
            let [first, second] = pages
                .clone()
                .map(|page| Tab::Single(Pane::browser(page, cx)));
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                shared.workspace.push_tab(by, Tab::beside(first, second));
                cx.notify();
            });
            pages
        })
    });
    draw(window, cx);
    pages.unwrap()
}

#[gpui_kit::test]
fn a_page_split_beside_another_asks_as_its_pane_closes(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("leave-split", cx);
    let host = FakeHost::serve("leave-split-host", cx);
    let [_, b] = two_pages(
        window,
        &shell,
        ("https://a.example/", "https://b.example/"),
        cx,
    );
    let pane_b = host_pane(&b, cx);
    let id = shell
        .read_with(cx, |shell, cx| shell.shared.read(cx).pane_showing(&b))
        .expect("b's pane");
    host.asked(cx);
    let panes = |cx: &TestAppContext| {
        cx.read(|cx| {
            ((shell.read(cx).shared.read(cx).workspace).tab_shown(Win::Main))
                .map_or(0, |tab| tab.panes().len())
        })
    };

    (cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| shell.close_pane(id, window, cx));
    }))
    .unwrap();
    draw(window, cx);
    assert_eq!(
        asked_of(&host, pane_b, cx),
        [AppRequest::Leave { pane: pane_b }]
    );
    assert_eq!(panes(cx), 2, "its pane stays until it may be left");
    may_leave(&host, pane_b, window, cx);
    assert_eq!(panes(cx), 1, "its pane goes");
}

/// What the app asked of each of `pages`, in order: whether the person may leave it, and that it
/// closes.
pub(super) fn asked_of_each(host: &FakeHost, cx: &mut TestAppContext) -> Vec<AppRequest> {
    (host.asked(cx).into_iter())
        .filter(|request| matches!(request, AppRequest::Leave { .. } | AppRequest::Close { .. }))
        .collect()
}

/// A close that takes two pages, `close`d by the person, asks the first, then the second; the
/// person staying on the second, both stay, and leaving both, what was closing goes, as `gone`
/// says.
fn asks_each(
    name: &str,
    close: impl Fn(&Entity<Shell>, AnyWindowHandle, &mut TestAppContext),
    gone: impl Fn(&Entity<Shell>, &TestAppContext) -> bool,
    cx: &mut TestAppContext,
) {
    let (window, shell, _) = shell_on(name, cx);
    let host = FakeHost::serve(&format!("{name}-host"), cx);
    let [a, b] = two_pages(
        window,
        &shell,
        ("https://a.example/", "https://b.example/"),
        cx,
    );
    let [a, b] = [host_pane(&a, cx), host_pane(&b, cx)];
    host.asked(cx);

    close(&shell, window, cx);
    draw(window, cx);
    assert_eq!(asked_of_each(&host, cx), [AppRequest::Leave { pane: a }]);
    may_leave(&host, a, window, cx);
    assert_eq!(
        asked_of_each(&host, cx),
        [AppRequest::Leave { pane: b }],
        "then the other"
    );
    asks_to_leave(&host, (b, 1), window, cx);
    in_dialog("escape", cx);
    host.says(
        HostEvent::LeaveAnswered {
            pane: b,
            may: false,
        },
        cx,
    );
    assert!(!gone(&shell, cx), "the person stayed on the second");
    assert_eq!(asked_of_each(&host, cx), [], "neither closes");

    close(&shell, window, cx);
    draw(window, cx);
    assert_eq!(
        asked_of_each(&host, cx),
        [AppRequest::Leave { pane: a }],
        "both are asked again"
    );
    may_leave(&host, a, window, cx);
    may_leave(&host, b, window, cx);
    assert!(gone(&shell, cx), "the person may leave both");
}

/// Whether the selected checkout has no tab but the launcher pane a branch with none shows.
pub(super) fn no_tabs(shell: &Entity<Shell>, cx: &TestAppContext) -> bool {
    cx.read(|cx| {
        let unit = shell.read(cx).shared.read(cx).workspace.branch(Win::Main);
        unit.is_none_or(
            |unit| matches!(unit.tabs(), [tab] if tab.first().kind() == PaneKind::Launcher),
        )
    })
}

#[gpui_kit::test]
fn a_tab_of_two_pages_asks_each_before_it_closes(cx: &mut TestAppContext) {
    let close = |shell: &Entity<Shell>, window: AnyWindowHandle, cx: &mut TestAppContext| {
        (cx.update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let at = (shell.shared.read(cx).workspace)
                    .shown_tab(shell.win)
                    .expect("a tab is shown");
                shell.close_tab_at(at, window, cx);
            });
        }))
        .unwrap();
    };
    asks_each("leave-two", close, no_tabs, cx);
}

#[gpui_kit::test]
fn removing_a_project_asks_each_of_its_pages_first(cx: &mut TestAppContext) {
    let remove = |shell: &Entity<Shell>, window: AnyWindowHandle, cx: &mut TestAppContext| {
        let project = cx.read(|cx| {
            (shell.read(cx).shared.read(cx).workspace)
                .project(Win::Main)
                .expect("a project")
                .clone()
        });
        let worktrees = crate::test_support::scratch("leave-project-worktrees");
        let listed = [project.first_part().seat.path.as_path()];
        crate::workspace_service::stand_in::serve_here("leave-project", &listed, &worktrees, cx);
        act(window, RemoveProject(project.key.clone()), cx);
    };
    let gone = |shell: &Entity<Shell>, cx: &TestAppContext| {
        cx.read(|cx| shell.read(cx).shared.read(cx).workspace.projects.is_empty())
    };
    asks_each("leave-project", remove, gone, cx);
}

#[gpui_kit::test]
fn closing_the_window_asks_each_page_first(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("leave-window", cx);
    let host = FakeHost::serve("leave-window-host", cx);
    let pane = host_pane(
        &open_page_view(window, &shell, "https://a.example/", cx),
        cx,
    );
    host.asked(cx);
    let closes = |cx: &mut TestAppContext| {
        (cx.update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| shell.ask_to_close(window, cx));
        }))
        .unwrap();
    };

    closes(cx);
    assert!(cx.windows().contains(&window), "it waits for the page");
    assert_eq!(asked_of_each(&host, cx), [AppRequest::Leave { pane }]);
    asks_to_leave(&host, (pane, 1), window, cx);
    in_dialog("escape", cx);
    assert!(cx.windows().contains(&window), "the person stayed");

    closes(cx);
    host.says(HostEvent::LeaveAnswered { pane, may: true }, cx);
    cx.run_until_parked();
    assert!(!cx.windows().contains(&window), "the window closes");
}

/// Quits as ⌘Q does, up to what it does once it may, which is kept in what's given back.
pub(super) fn quits(
    shell: &Entity<Shell>,
    window: AnyWindowHandle,
    cx: &mut TestAppContext,
) -> Rc<Cell<bool>> {
    let quit = Rc::new(Cell::new(false));
    let done = quit.clone();
    (cx.update_window(window, |_, _, cx| {
        shell.update(cx, |shell, cx| {
            shell.ask_all_then(move |_| done.set(true), cx);
        });
    }))
    .unwrap();
    draw(window, cx);
    quit
}

#[gpui_kit::test]
fn quitting_again_while_a_page_asks_waits_for_the_answer(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("leave-quit", cx);
    let host = FakeHost::serve("leave-quit-host", cx);
    let view = open_page_view(window, &shell, "https://a.example/", cx);
    let pane = host_pane(&view, cx);
    host.asked(cx);
    let quit = quits(&shell, window, cx);
    asks_to_leave(&host, (pane, 1), window, cx);
    assert_eq!(asked_of_each(&host, cx), [AppRequest::Leave { pane }]);

    let again = quits(&shell, window, cx);
    act(window, CloseTab, cx);
    assert_eq!(asked_of_each(&host, cx), [], "the page isn't asked again");
    assert_eq!((quit.get(), again.get()), (false, false));
    let agent = Actor {
        id: "a".into(),
        label: "Agent".into(),
    };
    let answered = view.update(cx, |view, cx| {
        view.agent_answers(&agent, DialogAction::Accept, None, cx)
    });
    assert_eq!(
        answered,
        Err(Unanswered::PersonAnswers(DialogKind::Leave)),
        "nor by an agent"
    );

    in_dialog("enter", cx);
    may_leave(&host, pane, window, cx);
    assert_eq!((quit.get(), again.get()), (true, false), "the first quits");
}

#[gpui_kit::test]
fn a_page_gone_as_the_person_quits_holds_nothing_up(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("leave-gone", cx);
    let host = FakeHost::serve("leave-gone-host", cx);
    let [a, b] = two_pages(
        window,
        &shell,
        ("https://a.example/", "https://b.example/"),
        cx,
    );
    let (first, second) = (host_pane(&a, cx), host_pane(&b, cx));
    let id = shell
        .read_with(cx, |shell, cx| shell.shared.read(cx).pane_showing(&a))
        .expect("a's pane");
    drop((a, b));
    host.asked(cx);
    let quit = quits(&shell, window, cx);
    assert_eq!(
        asked_of_each(&host, cx),
        [AppRequest::Leave { pane: first }]
    );

    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.close_pane_now(id, cx));
    });
    draw(window, cx);
    let asked = asked_of_each(&host, cx);
    assert!(
        asked.contains(&AppRequest::Leave { pane: second }),
        "an agent closed it: the next is asked, {asked:?}"
    );
    may_leave(&host, second, window, cx);
    assert!(quit.get());
}
