//! The checkouts the app holds: each worktree on this machine in the sidebar that a window has
//! selected keeps its [`Checkout`] while it's there, one for every window, which reads its changes
//! only while a window seen selects it (`checkout/sight.rs`); a worktree on another host has none
//! here, its files and git being its host's. What shows a checkout's state reads it here, as the
//! window it's in selects it: the chat's details card, Go to File and the viewers. Each window follows its selection after each change to it rather than
//! while it's drawn, so nothing is made mid-frame.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{AppContext as _, Context, Entity, EntityId, Window};

use super::{Shared, Shell};
use crate::checkout::Checkout;
use crate::model::Win;
use crate::place::Seat;

#[derive(Default)]
pub struct HeldCheckouts {
    /// The checkout of each worktree in the sidebar that a window has selected, by its path.
    held: HashMap<PathBuf, Entity<Checkout>>,
    /// The checkout each window selects, as it last told it.
    selected: HashMap<Win, PathBuf>,
}

impl HeldCheckouts {
    /// The checkout window `by` selects.
    pub fn selected(&self, by: Win) -> Option<&Entity<Checkout>> {
        self.held.get(self.selected.get(&by)?)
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
}

impl Shell {
    /// Points the checkouts at the one the window selects, the app holding it from now on if it
    /// doesn't: it reads its changes while the window's seen, and the one the window selected
    /// before no longer reads them for this window; and the Environment panel at the worktree the
    /// window selects (`follow_environment_panel`). Runs after each change to the shell, and as
    /// the window comes into sight or goes out of it.
    pub fn follow_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_environment_panel(cx);
        let (by, me, seen) = (self.win, cx.entity_id(), crate::sight::window_seen(window));
        self.shared
            .update(cx, |shared, cx| shared.follow_selection(by, me, seen, cx));
    }
}

impl Shared {
    /// Points the checkouts at the one on this machine window `by`, drawn by the shell `me`,
    /// selects, as [`Shell::follow_selection`] does, the window `seen` or not.
    fn follow_selection(&mut self, by: Win, me: EntityId, seen: bool, cx: &mut Context<Self>) {
        let selected = (self.workspace.branch(by)).and_then(|unit| Some(unit.local()?.to_owned()));
        let checkouts = &mut self.checkouts;
        if checkouts.selected.get(&by) != selected.as_ref() {
            if let Some(left) = checkouts.selected(by) {
                Checkout::show(left, me, false, cx);
            }
            match &selected {
                Some(root) => checkouts.selected.insert(by, root.clone()),
                None => checkouts.selected.remove(&by),
            };
        }
        let Some(root) = selected else {
            return;
        };
        let opened = |cx: &mut Context<Self>| cx.new(|cx| Checkout::new(root.clone(), cx));
        let checkout = (self.checkouts.held.entry(root.clone()))
            .or_insert_with(|| opened(cx))
            .clone();
        Checkout::show(&checkout, me, seen, cx);
    }

    /// Window `by`, drawn by the shell `me`, closed: the checkout it selected no longer reads
    /// its changes for it.
    pub(super) fn forget_selection(&mut self, by: Win, me: EntityId, cx: &mut Context<Self>) {
        if let Some(left) = self.checkouts.selected(by) {
            Checkout::show(left, me, false, cx);
        }
        self.checkouts.selected.remove(&by);
    }

    /// Lets go of the checkouts gone from the sidebar. Says how many.
    pub(super) fn let_go_of_checkouts_gone(&mut self) -> usize {
        let (checkouts, workspace) = (&mut self.checkouts, &self.workspace);
        let before = checkouts.held.len();
        let listed = |path: &PathBuf| workspace.unit_at(&Seat::here(path)).is_some();
        (checkouts.held).retain(|path, _| listed(path));
        (checkouts.selected).retain(|_, path| listed(path));
        before - checkouts.held.len()
    }
}
