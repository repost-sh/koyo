//! Looking at a page a pane draws, which no agent uses: it says its canvas's colour, which the
//! app paints behind it (`canvas.rs`), and zoomed it's laid out afresh.

use std::sync::mpsc::Receiver;

use koyo_browser_ipc::client::{Connection, Incoming};
use koyo_browser_ipc::{AppRequest, HostEvent, ViewAction, Zoom};
use serde_json::json;

use crate::asking::{evaluate, kept, until};
use crate::inside::{open, open_at, wait};
use crate::window;

/// The address of a page of nothing but `colour`.
fn page(colour: &str) -> String {
    format!("data:text/html,<title>{colour}</title><body style='margin:0;background:{colour}'></body>")
}

/// Painted white while it was hidden, the page a pane draws says its canvas is white once it's
/// drawn, and the black page gone to in it that it's black.
pub fn canvas(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    open_at(host, incoming, 1, &page("gray"), "gray")?;
    window::within(|| {
        kept(host, false)?;
        until(host, incoming, "document.visibilityState", &json!("hidden"))?;
        evaluate(host, incoming, "document.body.style.background = 'white'")?;
        window::show(1)?;
        says(incoming, "white", [255, 255, 255])?;
        let black = AppRequest::Navigate { pane: 1, url: page("black") };
        host.send(&black).map_err(|error| format!("navigate: {error}"))?;
        says(incoming, "black", [0, 0, 0])
    })
}

/// Waits for the page to say its canvas is `colour`.
fn says(incoming: &Receiver<Incoming>, what: &str, colour: [u8; 3]) -> Result<(), String> {
    wait(incoming, &format!("the page to say its canvas is {what}"), |event| match event {
        HostEvent::Canvas { pane: 1, canvas } => (*canvas == colour).then_some(()),
        _ => None,
    })
}

/// Zoomed to twice its size, the page a pane draws has half the room, and all of it again back
/// at its own.
pub fn zoom(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    open(host, incoming)?;
    window::within(|| {
        window::show(1)?;
        kept(host, false)?;
        until(host, incoming, "document.visibilityState", &json!("visible"))?;
        let room = "[innerWidth, innerHeight]";
        until(host, incoming, room, &json!([400, 300]))?;
        for (percent, has) in [(200, json!([200, 150])), (100, json!([400, 300]))] {
            let action = ViewAction::Zoom { level: Zoom(percent).level() };
            host.send(&AppRequest::View { pane: 1, action }).map_err(|error| format!("zoom: {error}"))?;
            until(host, incoming, room, &has)?;
            eprintln!("at {percent}% the page has {has}");
        }
        Ok(())
    })
}
