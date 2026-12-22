//! A terminal out of sight: its view makes no frames of the output it takes in, and its activity
//! panel reads none, until it's back in sight.

use gpui_kit::{App, Entity};
use koyo_term::TerminalView;

use super::{Terminals, panel::ActivityPanel};
use crate::model::TermRef;

/// A terminal tab whose sight changed: its view, its activity panel if it has one, and whether
/// it's in sight now.
pub(crate) struct Sighted {
    view: Entity<TerminalView>,
    panel: Option<Entity<ActivityPanel>>,
    now: bool,
}

impl Terminals {
    /// The terminal tabs whose sight changed, as `seen` says of each terminal it decides on,
    /// noted as told: a window decides on the terminals of the tabs it holds alone, `seen`
    /// saying nothing of the others.
    pub(crate) fn sight_changed(&self, seen: impl Fn(&TermRef) -> Option<bool>) -> Vec<Sighted> {
        let mut changed = Vec::new();
        for (terminal, made) in &self.views {
            let Some(now) = seen(terminal) else {
                continue;
            };
            if made.seen.replace(now) != now {
                let panel = self.panels.get(terminal).cloned();
                changed.push(Sighted {
                    view: made.view.clone(),
                    panel,
                    now,
                });
            }
        }
        changed
    }
}

impl Sighted {
    /// Tells the view, and its activity panel, whether it's in sight now.
    pub(crate) fn tell(self, cx: &mut App) {
        let now = self.now;
        self.view.update(cx, |view, _| view.set_seen(now));
        if let Some(panel) = self.panel {
            panel.update(cx, |panel, cx| panel.set_seen(now, cx));
        }
    }
}
