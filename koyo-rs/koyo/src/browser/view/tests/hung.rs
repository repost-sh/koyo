//! A page whose renderer stopped answering, which the person waits for or stops.

use gpui_kit::{TestAppContext, px, size};
use koyo_browser_ipc::{AppRequest, HostEvent, Hung};

use super::super::*;
use crate::browser::host::fake::FakeHost;
use crate::test_support::{draw, in_window};

/// A page open at an address, on a host that answers nothing.
fn open_page(cx: &mut TestAppContext) -> (FakeHost, Entity<BrowserView>, PaneId) {
    cx.update(crate::test_support::init);
    let host = FakeHost::serve("hung", cx);
    let (window, view) = in_window(size(px(800.), px(600.)), cx, |window, cx| {
        let url = "https://example.com/".to_owned();
        let project = crate::place::Seat::here("/work/app").stand_in_key();
        cx.new(|cx| BrowserView::new(url, Some(&project), window, cx))
    });
    draw(window, cx);
    let pane = view.read_with(cx, |view, _| view.pane);
    (host, view, pane)
}

fn asked_about_hanging(host: &FakeHost, cx: &mut TestAppContext) -> Vec<AppRequest> {
    (host.asked(cx).into_iter())
        .filter(|asked| matches!(asked, AppRequest::Hung { .. }))
        .collect()
}

/// Whether the page's notice says it stopped answering, as `stopping` says.
fn says(view: &Entity<BrowserView>, cx: &mut TestAppContext) -> Option<bool> {
    view.read_with(cx, |view, _| match view.notice {
        Some(Notice::Unresponsive { stopping }) => Some(stopping),
        _ => None,
    })
}

/// The page that stopped answering is covered until it answers, or the person waits for it;
/// one the person stops says so, asks nothing more, and is covered until its renderer goes, as
/// a crashed one is.
#[gpui_kit::test]
fn a_page_that_stopped_answering_is_waited_for_or_stopped(cx: &mut TestAppContext) {
    let (host, view, pane) = open_page(cx);
    host.says(HostEvent::Unresponsive { pane }, cx);
    assert_eq!(says(&view, cx), Some(false), "the person is asked");
    host.says(HostEvent::Responsive { pane }, cx);
    assert_eq!(says(&view, cx), None, "the page answered");

    host.says(HostEvent::Unresponsive { pane }, cx);
    view.update(cx, |view, cx| view.hung(Hung::Wait, cx));
    assert_eq!(says(&view, cx), None, "the person waits");
    host.says(HostEvent::Unresponsive { pane }, cx);
    view.update(cx, |view, cx| view.hung(Hung::Stop, cx));
    assert_eq!(says(&view, cx), Some(true), "covered until the renderer goes");
    view.update(cx, |view, cx| view.hung(Hung::Stop, cx));
    let asked = [Hung::Wait, Hung::Stop].map(|choice| AppRequest::Hung { pane, choice });
    assert_eq!(asked_about_hanging(&host, cx), asked, "the host is told once each time");

    let reason = "You stopped this page, which wasn't responding.";
    host.says(HostEvent::Gone { pane, reason: reason.into() }, cx);
    view.read_with(cx, |view, _| {
        assert!(matches!(&view.notice, Some(Notice::Gone(said)) if said == reason));
    });
}
