//! A page says the colour of its canvas as it first shows and as it changes, nothing while it's
//! left alone or hidden, and what changed meanwhile once it's shown again.

use koyo_browser_ipc::{AppRequest, HostEvent};
use std::time::{Duration, Instant};

use crate::agents::cdp;
use crate::support::{Session, VIEWPORT, close, launch, until};

/// The colours pane 1's page says until `done` holds of an event, or `within` is over.
fn told(
    session: &mut Session,
    within: Duration,
    mut done: impl FnMut(&HostEvent, &[[u8; 3]]) -> bool,
) -> Vec<[u8; 3]> {
    let mut canvases = Vec::new();
    session.pump(Instant::now() + within, |event| {
        if let HostEvent::Canvas { pane: 1, canvas } = event {
            canvases.push(*canvas);
        }
        done(event, &canvases)
    });
    canvases
}

/// Paints pane 1's page `colour`, as the agent's command `call`.
fn paint(session: &mut Session, call: u64, colour: &str) {
    let expression = format!("document.body.style.background = '{colour}'");
    cdp(session, call, "Runtime.evaluate", serde_json::json!({ "expression": expression }));
}

#[test]
#[ignore = "Needs a packaged browser engine; see the module docs"]
fn a_page_says_its_canvas_as_it_shows_and_changes_and_nothing_left_alone() {
    let launch = launch("canvas");
    let mut session = Session::start(&launch);
    let page = "data:text/html,<title>Canvas</title><body style='margin:0;background:rgb(255,255,255)'>still</body>";
    let open = AppRequest::Open { pane: 1, url: page.into(), viewport: VIEWPORT, profile: "smoke".into() };
    session.host.send(&open).expect("open");
    let mut loaded = false;
    let first = told(&mut session, Duration::from_secs(30), |event, canvases| {
        loaded |= matches!(event, HostEvent::Page { pane: 1, state } if state.title == "Canvas" && !state.loading);
        loaded && !canvases.is_empty()
    });
    assert_eq!(first.last(), Some(&[255; 3]), "the page said its canvas as it showed");

    let alone = told(&mut session, Duration::from_secs(3), |_, _| false);
    assert_eq!(alone, Vec::<[u8; 3]>::new(), "a page left alone said its canvas again");

    paint(&mut session, 1, "rgb(0, 0, 0)");
    let dark = told(&mut session, Duration::from_secs(10), |_, canvases| !canvases.is_empty());
    assert_eq!(dark.last(), Some(&[0; 3]), "the page said it turned dark");

    session.host.send(&AppRequest::Sight { pane: 1, kept: false, seen: true }).expect("hide");
    let state = "JSON.stringify(document.visibilityState)";
    until(&mut session, state, "the page hidden", Duration::from_secs(10), |state| state == "hidden");
    paint(&mut session, 2, "rgb(255, 255, 255)");
    let hidden = told(&mut session, Duration::from_secs(3), |_, _| false);
    assert_eq!(hidden, Vec::<[u8; 3]>::new(), "a hidden page said its canvas");

    session.host.send(&AppRequest::Sight { pane: 1, kept: true, seen: true }).expect("show");
    let shown = told(&mut session, Duration::from_secs(10), |_, canvases| !canvases.is_empty());
    assert_eq!(shown.last(), Some(&[255; 3]), "shown again, the page said what changed meanwhile");
    close(session, &launch);
}
