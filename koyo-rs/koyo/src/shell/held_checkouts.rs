//! The checkouts the app holds: each worktree in the sidebar that a window has selected keeps its
//! [`Checkout`] while it's there, one for every window, which reads its changes only while a
//! window seen selects it (`checkout/sight.rs`). What shows a checkout's state reads it here, as
//! the window it's in selects it: the Changes button in a pane's header, the chat's details
//! card, Go to File and the viewers. Each window follows its selection after each change to it
//! rather than while it's drawn, so nothing is made mid-frame.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{AppContext as _, Context, Entity, EntityId, Subscription, Window};

use super::{Shared, Shell};
use crate::checkout::{Checkout, HeadMoved, TotalsChanged};
use crate::model::Win;

/// One checkout the app holds.
struct Held {
    checkout: Entity<Checkout>,
    /// The lines its changes add and remove, for the Changes button: the shells read these, not
    /// the checkout, which would draw them again at each of the checkout's changes.
    totals: (u32, u32),
    _subscriptions: [Subscription; 2],
}

#[derive(Default)]
pub struct HeldCheckouts {
    /// The checkout of each worktree in the sidebar that a window has selected, by its path.
    held: HashMap<PathBuf, Held>,
    /// The checkout each window selects, as it last told it.
    selected: HashMap<Win, PathBuf>,
}

impl HeldCheckouts {
    fn shown(&self, by: Win) -> Option<&Held> {
        self.held.get(self.selected.get(&by)?)
    }

    /// The checkout window `by` selects.
    pub fn selected(&self, by: Win) -> Option<&Entity<Checkout>> {
        Some(&self.shown(by)?.checkout)
    }

    /// The checkout window `by` selects, if it's the one at `root`.
    pub fn selected_at(&self, by: Win, root: &Path) -> Option<&Entity<Checkout>> {
        self.selected(by).filter(|_| self.is_selected(by, root))
    }

    fn is_selected(&self, by: Win, root: &Path) -> bool {
        self.selected
            .get(&by)
            .is_some_and(|selected| selected == root)
    }

    /// The lines the changes of the checkout at `root` add and remove, while it's the one window
    /// `by` selects and they've been read.
    pub fn totals_in(&self, by: Win, root: &Path) -> (u32, u32) {
        let shown = self.shown(by).filter(|_| self.is_selected(by, root));
        shown.map_or((0, 0), |held| held.totals)
    }
}

impl Shell {
    /// Points the checkouts at the one the window selects, the app holding it from now on if it
    /// doesn't: it reads its changes while the window's seen, and the one the window selected
    /// before no longer reads them for this window. Runs after each change to the shell, and as
    /// the window comes into sight or goes out of it.
    pub fn follow_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (by, me, seen) = (self.win, cx.entity_id(), crate::sight::window_seen(window));
        self.shared
            .update(cx, |shared, cx| shared.follow_selection(by, me, seen, cx));
    }
}

impl Shared {
    /// Points the checkouts at the one window `by`, drawn by the shell `me`, selects, as
    /// [`Shell::follow_selection`] does, the window `seen` or not.
    fn follow_selection(&mut self, by: Win, me: EntityId, seen: bool, cx: &mut Context<Self>) {
        let selected = (self.workspace.branch(by)).map(|branch| branch.worktree.path.clone());
        let checkouts = &mut self.checkouts;
        if checkouts.selected.get(&by) != selected.as_ref() {
            if let Some(left) = checkouts.shown(by) {
                Checkout::show(&left.checkout, me, false, cx);
            }
            match &selected {
                Some(root) => checkouts.selected.insert(by, root.clone()),
                None => checkouts.selected.remove(&by),
            };
        }
        let Some(root) = selected else {
            return;
        };
        if !self.checkouts.held.contains_key(&root) {
            let held = Self::hold(root.clone(), cx);
            self.checkouts.held.insert(root.clone(), held);
        }
        if let Some(held) = self.checkouts.held.get(&root) {
            Checkout::show(&held.checkout, me, seen, cx);
        }
    }

    /// The checkout at `root`, opened now: its totals kept for the Changes button, and its
    /// project read again once its `HEAD` moves.
    fn hold(root: PathBuf, cx: &mut Context<Self>) -> Held {
        let checkout = cx.new(|cx| Checkout::new(root.clone(), cx));
        let counted = root.clone();
        let totals = cx.subscribe(&checkout, move |shared, _, TotalsChanged(totals), cx| {
            if let Some(held) = shared.checkouts.held.get_mut(&counted) {
                held.totals = *totals;
            }
            let selected = shared.checkouts.selected.values();
            if selected.into_iter().any(|selected| *selected == counted) {
                cx.notify();
            }
        });
        let moved = cx.subscribe(&checkout, move |shared, _, _: &HeadMoved, cx| {
            let project = shared.workspace.project_of(&root);
            if let Some(project) = project.map(|project| project.path.clone()) {
                shared.reload_project(project, cx);
            }
        });
        Held {
            totals: checkout.read(cx).totals(),
            checkout,
            _subscriptions: [totals, moved],
        }
    }

    /// Window `by`, drawn by the shell `me`, closed: the checkout it selected no longer reads
    /// its changes for it.
    pub(super) fn forget_selection(&mut self, by: Win, me: EntityId, cx: &mut Context<Self>) {
        if let Some(left) = self.checkouts.shown(by) {
            Checkout::show(&left.checkout, me, false, cx);
        }
        self.checkouts.selected.remove(&by);
    }

    /// Lets go of the checkouts gone from the sidebar. Says how many.
    pub(super) fn let_go_of_checkouts_gone(&mut self) -> usize {
        let (checkouts, workspace) = (&mut self.checkouts, &self.workspace);
        let before = checkouts.held.len();
        (checkouts.held).retain(|path, _| workspace.project_of(path).is_some());
        (checkouts.selected).retain(|_, path| workspace.project_of(path).is_some());
        before - checkouts.held.len()
    }
}
