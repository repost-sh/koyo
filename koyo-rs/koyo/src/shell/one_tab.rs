//! Panes the window has one of, the agent desktop's, each device's and a checkout's Editor:
//! the one that's open, wherever it is, or a new one at a [`Place`]. Whoever opens it names
//! the place: the person's menus on the selected checkout, the person in a chat or a terminal
//! beside it (`editor_tab`), an agent's tool where the agent is (`control/exec/beside.rs`).

use gpui_kit::Context;

use super::Shared;
use crate::model::{Edge, Pane, Spot, Tab, Win};

/// Where such a pane opens, and whether one that's open already is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// On the selected checkout, shown, in a tab of its own; one open already is shown where
    /// it is.
    Shown,
    /// On the selected checkout, shown, at the right of this pane in its tab; one open
    /// already is brought there from wherever it is.
    Beside(u64),
    /// Out of sight on the checkout at `(project, branch)`, right after its tab at the place
    /// given, the tab the checkout shows left shown; given no tab, as a checkout with none
    /// gives, it's the one that checkout shows. `None`, there's no checkout to open on. One
    /// open already is left as it is.
    After(Option<((usize, usize), Option<usize>)>),
}

impl Shared {
    /// The place on the selected checkout: shown, or out of sight after the tab it shows.
    pub(crate) fn place(&self, by: Win, shown: bool) -> Place {
        if shown {
            Place::Shown
        } else {
            let workspace = &self.workspace;
            let shown = workspace.branch(by).and_then(|unit| unit.shown(by));
            Place::After(
                workspace
                    .selected_checkout(by)
                    .map(|checkout| (checkout, shown)),
            )
        }
    }

    /// The pane `open` found, shown where `place` says; else the one `make` makes, at
    /// `place`. `None` with no checkout to open it on.
    pub(crate) fn one_pane(
        &mut self,
        by: Win,
        open: Option<((usize, usize, usize), u64)>,
        place: Place,
        make: impl FnOnce(&mut Self, &mut Context<Self>) -> Pane,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        match open {
            Some(open) => Some(self.show_one(by, open, place, cx)),
            None => self.place_one(by, place, make, cx),
        }
    }

    /// The pane at `open`, as `((project, branch, tab), pane)`, shown where `place` says, as
    /// window `by` asks: its tab shown, brought beside another pane, or left out of sight.
    pub(crate) fn show_one(
        &mut self,
        by: Win,
        ((project, branch, tab), pane): ((usize, usize, usize), u64),
        place: Place,
        cx: &mut Context<Self>,
    ) -> u64 {
        match place {
            Place::Shown => self.show_where_held(by, (project, branch, tab), cx),
            Place::Beside(beside) => {
                self.move_beside(by, pane, beside, Edge::Right);
            }
            Place::After(_) => return pane,
        }
        cx.notify();
        pane
    }

    /// Shows the tab at `(project, branch, tab)` as window `by` asks: in the window holding it,
    /// brought in front when that's another, and in `by` too if it lists it, as the main window
    /// lists every tab.
    pub(crate) fn show_where_held(
        &mut self,
        by: Win,
        (project, branch, tab): (usize, usize, usize),
        cx: &mut Context<Self>,
    ) {
        let spot = Spot::Checkout(project, branch, tab);
        let holder = self.workspace.holder_of(spot);
        if self.workspace.lists(by, spot) {
            self.workspace.select_tab(by, project, branch, tab);
        }
        if holder == by {
            return;
        }
        self.workspace.select_tab(holder, project, branch, tab);
        if let Some((handle, _)) = self.window(holder) {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            });
        }
    }

    /// The pane `make` makes, new, at `place`, as window `by` asks. `None`, and nothing made,
    /// with no checkout to open it on.
    pub(crate) fn place_one(
        &mut self,
        by: Win,
        place: Place,
        make: impl FnOnce(&mut Self, &mut Context<Self>) -> Pane,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let after = match place {
            Place::Shown | Place::Beside(_) => None,
            Place::After(after) => Some(after?),
        };
        let pane = make(self, cx);
        let id = pane.id;
        let tab = Tab::Single(pane);
        match after {
            None => self.workspace.push_tab(by, tab),
            Some(((project, branch), after)) => {
                let unit = self.workspace.unit_mut(project, branch)?;
                unit.insert(after.map_or(0, |after| after + 1), tab, by);
            }
        }
        if let Place::Beside(beside) = place {
            self.move_beside(by, id, beside, Edge::Right);
        }
        cx.notify();
        (self.workspace.find_pane(|pane| pane.id == id)).map(|_| id)
    }
}
