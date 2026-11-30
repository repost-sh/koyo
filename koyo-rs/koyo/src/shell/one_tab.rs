//! Panes the window has one of, the agent desktop's and each device's: the one that's open,
//! wherever it is, or a new one in a tab of its own at a [`Place`]. Whoever opens it names
//! the place: the person's menus on the selected checkout, an agent's tool where the agent
//! is (`control/exec/beside.rs`).

use gpui_kit::Context;

use super::Shell;
use crate::model::{BranchUnit, Pane, Tab};

/// Where the tab of such a pane opens, and whether one that's open already is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// On the selected checkout, shown; one open already is shown where it is.
    Shown,
    /// Out of sight on the checkout at `(project, branch)`, right after its tab at the place
    /// given, the tab the checkout shows left shown; given no tab, as a checkout with none
    /// gives, it's the one that checkout shows. `None`, there's no checkout to open on. One
    /// open already is left as it is.
    After(Option<((usize, usize), Option<usize>)>),
}

impl Shell {
    /// The place on the selected checkout: shown, or out of sight after the tab it shows.
    pub(crate) fn place(&self, shown: bool) -> Place {
        if shown {
            Place::Shown
        } else {
            let workspace = &self.workspace;
            let shown = workspace.branch().and_then(BranchUnit::shown);
            Place::After(workspace.selected_checkout().map(|checkout| (checkout, shown)))
        }
    }

    /// The pane `open` found, shown when `place` says; else the one `make` makes, in a tab
    /// of its own at `place`. `None` with no checkout to open it on.
    pub(crate) fn one_pane(
        &mut self,
        open: Option<((usize, usize, usize), u64)>,
        place: Place,
        make: impl FnOnce(&mut Self, &mut Context<Self>) -> Pane,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if let Some(((project, branch, tab), pane)) = open {
            if place == Place::Shown {
                self.workspace.select_tab(project, branch, tab);
                cx.notify();
            }
            return Some(pane);
        }
        let after = match place {
            Place::Shown => None,
            Place::After(after) => Some(after?),
        };
        let pane = make(self, cx);
        let id = pane.id;
        let tab = Tab::Single(pane);
        match after {
            None => self.workspace.push_tab(tab),
            Some(((project, branch), after)) => {
                let unit = self.workspace.unit_mut(project, branch)?;
                unit.insert(after.map_or(0, |after| after + 1), tab);
            }
        }
        cx.notify();
        (self.workspace.find_pane(|pane| pane.id == id)).map(|_| id)
    }
}
