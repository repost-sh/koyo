//! Text typed in the launcher floating over the window and dismissed, offered again by the next
//! launcher for a while, as Zen keeps it. A launcher pane keeps what's typed in it, and a tab
//! closed is not dismissed.

use std::time::{Duration, Instant};

use gpui_kit::{App, Global};

use super::Kind;

/// How long text typed and dismissed is offered again, as Zen's `zen.urlbar.wait-to-clear`.
const REMEMBERED: Duration = Duration::from_secs(45);

/// The text dismissed lately, and its kind.
struct Dismissed {
    text: String,
    kind: Kind,
    at: Instant,
}

impl Global for Dismissed {}

/// Keeps `text`, typed for a tab of `kind` in a launcher dismissed, unless it's blank.
pub(super) fn keep(text: &str, kind: Kind, cx: &mut App) {
    if !text.trim().is_empty() {
        cx.set_global(Dismissed {
            text: text.to_owned(),
            kind,
            at: Instant::now(),
        });
    }
}

/// The text dismissed lately and its kind, taken; nothing, for a browser tab, otherwise.
pub(super) fn take(cx: &mut App) -> (String, Kind) {
    let kept = match cx.try_global::<Dismissed>() {
        Some(dismissed) if dismissed.at.elapsed() < REMEMBERED => {
            (dismissed.text.clone(), dismissed.kind)
        }
        _ => (String::new(), Kind::Browser),
    };
    if cx.has_global::<Dismissed>() {
        cx.remove_global::<Dismissed>();
    }
    kept
}
