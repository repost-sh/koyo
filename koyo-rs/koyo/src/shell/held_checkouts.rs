//! The checkouts the window holds: each worktree in the sidebar that has been selected keeps its
//! [`Checkout`] while it's there, which reads its changes only while it's the one selected. What
//! shows a checkout's state reads it here: the Changes button in a pane's header, the chat's
//! details card, Go to File and the viewers. The window follows the selection after each change
//! to it rather than while it's drawn, so nothing is made mid-frame.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};

use super::Shell;
use crate::checkout::{Checkout, HeadMoved, TotalsChanged};

/// One checkout the window holds.
struct Held {
    checkout: Entity<Checkout>,
    /// The lines its changes add and remove, for the Changes button: the shell reads these, not
    /// the checkout, which would draw it again at each of the checkout's changes.
    totals: (u32, u32),
    _subscriptions: [Subscription; 2],
}

#[derive(Default)]
pub struct HeldCheckouts {
    /// The checkout of each worktree in the sidebar that has been selected, by its path.
    held: HashMap<PathBuf, Held>,
    /// The checkout selected, as they were last told.
    selected: Option<PathBuf>,
}

impl HeldCheckouts {
    fn shown(&self) -> Option<&Held> {
        self.held.get(self.selected.as_deref()?)
    }

    /// The selected checkout.
    pub fn selected(&self) -> Option<&Entity<Checkout>> {
        Some(&self.shown()?.checkout)
    }

    /// The selected checkout, if it's the one at `root`.
    pub fn selected_at(&self, root: &Path) -> Option<&Entity<Checkout>> {
        self.selected().filter(|_| self.is_selected(root))
    }

    fn is_selected(&self, root: &Path) -> bool {
        self.selected.as_deref() == Some(root)
    }

    /// The lines the changes of the checkout at `root` add and remove, while it's the selected
    /// one and they've been read.
    pub fn totals_in(&self, root: &Path) -> (u32, u32) {
        let shown = self.shown().filter(|_| self.is_selected(root));
        shown.map_or((0, 0), |held| held.totals)
    }
}

impl Shell {
    /// Points the checkouts at the selected one, holding it from now on if it isn't held: it
    /// reads its changes, and the one selected before stops. Runs after each change to the
    /// shell.
    pub fn follow_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = (self.workspace.branch()).map(|branch| branch.worktree.path.clone());
        let checkouts = &mut self.checkouts;
        if checkouts.selected != selected {
            if let Some(left) = checkouts.shown() {
                Checkout::show(&left.checkout, false, cx);
            }
            checkouts.selected.clone_from(&selected);
        }
        let Some(root) = selected else {
            return;
        };
        if !self.checkouts.held.contains_key(&root) {
            let held = Self::hold(root.clone(), window, cx);
            self.checkouts.held.insert(root.clone(), held);
        }
        if let Some(held) = self.checkouts.held.get(&root) {
            Checkout::show(&held.checkout, true, cx);
        }
    }

    /// The checkout at `root`, opened now: its totals kept for the Changes button, and its
    /// project read again once its `HEAD` moves.
    fn hold(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Held {
        let checkout = cx.new(|cx| Checkout::new(root.clone(), window, cx));
        let counted = root.clone();
        let totals = cx.subscribe(&checkout, move |shell, _, TotalsChanged(totals), cx| {
            if let Some(held) = shell.checkouts.held.get_mut(&counted) {
                held.totals = *totals;
            }
            if shell.checkouts.is_selected(&counted) {
                cx.notify();
            }
        });
        let moved = cx.subscribe(&checkout, move |shell, _, _: &HeadMoved, cx| {
            let project = shell.workspace.project_of(&root);
            if let Some(project) = project.map(|project| project.path.clone()) {
                shell.reload_project(project, cx);
            }
        });
        Held {
            totals: checkout.read(cx).totals(),
            checkout,
            _subscriptions: [totals, moved],
        }
    }

    /// Lets go of the checkouts gone from the sidebar. Says how many.
    pub(crate) fn let_go_of_checkouts_gone(&mut self) -> usize {
        let (checkouts, workspace) = (&mut self.checkouts, &self.workspace);
        let before = checkouts.held.len();
        (checkouts.held).retain(|path, _| workspace.project_of(path).is_some());
        before - checkouts.held.len()
    }
}
