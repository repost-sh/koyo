//! The colour a page's canvas is painted, which the app paints behind the page
//! ([`HostEvent::Canvas`]): the renderer's watcher works it out in the page's main frame as the
//! page first shows and as something that could change it happens, and says it only when it
//! changed (`renderer`); the host tells the app.
use cef::{CefString, ImplListValue, ImplProcessMessage, ProcessMessage};
use koyo_browser_ipc::{HostEvent, PaneId};

pub(crate) mod renderer;

/// The watcher's process messages' name.
const TOLD: &str = "koyo-canvas";

/// A process message from a page's renderer: `true` when it was the watcher's, whose colour the
/// app is told.
pub(crate) fn from_renderer(pane: PaneId, message: &ProcessMessage) -> bool {
    if CefString::from(&message.name()).to_string() != TOLD {
        return false;
    }
    let said = (message.argument_list())
        .map(|args| CefString::from(&args.string(0)).to_string())
        .unwrap_or_default();
    if let Some(canvas) = parse(&said) {
        crate::host::send(&HostEvent::Canvas { pane, canvas });
    }
    true
}

/// What the watcher said: the canvas's red, green and blue, space-separated; none if it's of
/// another shape.
fn parse(said: &str) -> Option<[u8; 3]> {
    let parts: Vec<u8> = said.split(' ').filter_map(|part| part.parse().ok()).collect();
    <[u8; 3]>::try_from(parts).ok()
}

#[cfg(test)]
mod tests;
