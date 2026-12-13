//! A page whose renderer stops answering says so, as Chrome asks the person to wait for it or
//! exit it, though an agent's commands went to it: Chromium waits on a renderer without end only
//! while it's being debugged (`script/cef-patches/unresponsive-unless-debugged.patch`).

use std::time::{Duration, Instant};

use koyo_browser_ipc::{AppRequest, HostEvent, Hung};

use crate::agents;
use crate::support::{Session, close, launch, open};

/// Opens a page in pane 1 and keeps its renderer busy, by an agent's command, for `seconds`.
fn busy(session: &mut Session, seconds: u32) {
    open(session, "data:text/html,<title>busy</title>", "busy");
    let script = format!("const end = Date.now() + {seconds} * 1000; while (Date.now() < end) {{}} 1");
    agents::cdp(session, 900, "Runtime.evaluate", serde_json::json!({ "expression": script }));
}

/// Presses a key in pane 1's page, which its renderer is to answer, once it's busy: Blink runs
/// input ahead of other work, so a key pressed as the agent's command arrives is answered first.
fn press(session: &mut Session) {
    session.pump(Instant::now() + Duration::from_secs(1), |_| false);
    let key = serde_json::json!({ "type": "rawKeyDown", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65 });
    agents::cdp(session, 901, "Input.dispatchKeyEvent", key);
}

/// Waits for pane 1's page to say it stopped answering.
fn unresponsive(session: &mut Session) {
    session.wait("the page to stop answering", |event| match event {
        HostEvent::Gone { pane: 1, .. } => panic!("the renderer went"),
        HostEvent::Unresponsive { pane: 1 } => true,
        _ => false,
    });
}

/// A page that answers again after a while says so.
#[test]
#[ignore = "Needs a packaged browser engine; see the module docs"]
fn a_page_that_stops_answering_says_so_and_again_once_it_answers() {
    let launch = launch("hung-for-a-while");
    let mut session = Session::start(&launch);
    busy(&mut session, 25);
    press(&mut session);
    unresponsive(&mut session);
    session.wait("the page to answer again", |event| matches!(event, HostEvent::Responsive { pane: 1 }));
    close(session, &launch);
}

/// A page that never answers again goes once the person stops it, which the reason says.
#[test]
#[ignore = "Needs a packaged browser engine; see the module docs"]
fn a_page_that_stops_answering_goes_when_the_person_stops_it() {
    let launch = launch("hung-stopped");
    let mut session = Session::start(&launch);
    busy(&mut session, 600);
    press(&mut session);
    unresponsive(&mut session);
    (session.host.send(&AppRequest::Hung { pane: 1, choice: Hung::Stop })).expect("stop");
    session.wait("the renderer to go", |event| match event {
        HostEvent::Gone { pane: 1, reason } => {
            assert!(reason.contains("stopped"), "{reason}");
            true
        }
        _ => false,
    });
    close(session, &launch);
}
