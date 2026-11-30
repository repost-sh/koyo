//! A checkout's tabs while it has any: their order, the one shown, and whether they're collapsed
//! under the branch's row in the sidebar (`docs/sidebar.md` 5). There's always a tab in it and
//! the one shown is one of them: a checkout with no tab has no group (`BranchUnit`), so nothing
//! is shown on it and nothing is collapsed. Its fields are this file's alone; every change to
//! them is one of its methods.

use super::{Edge, Tab};

#[derive(Clone, Debug)]
pub(super) struct TabGroup {
    tabs: Vec<Tab>,
    shown: usize,
    collapsed: bool,
}

impl TabGroup {
    /// `tab` alone, shown, its row listed.
    pub(super) fn of(tab: Tab) -> Self {
        TabGroup {
            tabs: vec![tab],
            shown: 0,
            collapsed: false,
        }
    }

    /// `tabs` as they were kept, the one at `shown` shown, or the last when there's none there,
    /// `collapsed` or not: none with no tab.
    pub(super) fn kept(tabs: Vec<Tab>, shown: usize, collapsed: bool) -> Option<Self> {
        let last = tabs.len().checked_sub(1)?;
        Some(TabGroup {
            tabs,
            shown: shown.min(last),
            collapsed,
        })
    }

    pub(super) fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// The tabs, each to change where it is: none joins or leaves.
    pub(super) fn tabs_mut(&mut self) -> &mut [Tab] {
        &mut self.tabs
    }

    /// The place of the tab shown.
    pub(super) fn shown(&self) -> usize {
        self.shown
    }

    /// Shows the tab at `at`; with none there, the one shown stays.
    pub(super) fn show(&mut self, at: usize) {
        if at < self.tabs.len() {
            self.shown = at;
        }
    }

    pub(super) fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    /// Collapses the tabs under their branch's row, or lists them again.
    pub(super) fn toggle_collapsed(&mut self) {
        self.collapsed = !self.collapsed;
    }

    /// Puts `tab` at `at` among the tabs, or after them, the one shown left shown: where it is.
    pub(super) fn insert(&mut self, at: usize, tab: Tab) -> usize {
        let at = at.min(self.tabs.len());
        self.tabs.insert(at, tab);
        if self.shown >= at {
            self.shown += 1;
        }
        at
    }

    /// Puts `tabs` before the ones it has, the one shown left shown.
    pub(super) fn prepend(&mut self, tabs: Vec<Tab>) {
        self.shown += tabs.len();
        self.tabs.splice(0..0, tabs);
    }

    /// Closes the tab at `at`, handing it back: the one shown stays shown, or its left
    /// neighbour takes over. What's left of the group, which goes with its last tab.
    pub(super) fn without(mut self, at: usize) -> (Option<Self>, Option<Tab>) {
        if at >= self.tabs.len() {
            return (Some(self), None);
        }
        let closed = self.tabs.remove(at);
        if self.tabs.is_empty() {
            return (None, Some(closed));
        }
        if self.shown > at || self.shown >= self.tabs.len() {
            self.shown = self.shown.saturating_sub(1);
        }
        (Some(self), Some(closed))
    }

    fn tab_with(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.has_pane(id))
    }

    /// Puts the tab at `from` at `edge` of pane `target`, in whichever tab holds it, and
    /// shows that tab; the tab moved leaves the strip. False when there's no such tab or
    /// pane, or the pane is in the tab moved.
    pub(super) fn drop_tab(&mut self, from: usize, target: u64, edge: Edge) -> bool {
        let Some(to) = self.tab_with(target) else {
            return false;
        };
        if from == to || from >= self.tabs.len() {
            return false;
        }
        let incoming = self.tabs.remove(from);
        let to = if from < to { to - 1 } else { to };
        self.tabs[to].place(target, edge, incoming);
        self.shown = to;
        true
    }

    /// Moves pane `id` to `edge` of pane `target`, and shows the tab it's in then. A tab's
    /// only pane moves with its tab.
    pub(super) fn move_pane(&mut self, id: u64, target: u64, edge: Edge) -> bool {
        let (Some(from), Some(to)) = (self.tab_with(id), self.tab_with(target)) else {
            return false;
        };
        if id == target {
            return false;
        }
        if matches!(self.tabs[from], Tab::Single(_)) {
            return self.drop_tab(from, target, edge);
        }
        let Some(pane) = self.tabs[from].take(id) else {
            return false;
        };
        self.tabs[to].place(target, edge, Tab::Single(pane));
        self.shown = to;
        true
    }

    /// Takes pane `id` out of its split into a tab of its own at `at` in the strip, and
    /// shows it; a tab's only pane moves its tab there.
    pub(super) fn pane_to_tab(&mut self, id: u64, at: usize) -> bool {
        let Some(from) = self.tab_with(id) else {
            return false;
        };
        if matches!(self.tabs[from], Tab::Single(_)) {
            self.move_tab(from, at);
            return true;
        }
        let Some(pane) = self.tabs[from].take(id) else {
            return false;
        };
        let at = at.min(self.tabs.len());
        self.tabs.insert(at, Tab::Single(pane));
        self.shown = at;
        true
    }

    /// Moves the tab at `from` to where the tab at `to` is, and shows it.
    pub(super) fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(from);
        let to = to.min(self.tabs.len());
        self.tabs.insert(to, tab);
        self.shown = to;
    }

    /// Joins the tab at `from` to the tab at `onto`, side by side, on its right when
    /// `after`, every column sharing the room evenly, and shows them; the tab joined leaves
    /// the strip. False when either is missing, or they're the same.
    pub(super) fn join_tabs(&mut self, from: usize, onto: usize, after: bool) -> bool {
        let count = self.tabs.len();
        if from == onto || from >= count || onto >= count {
            return false;
        }
        let incoming = self.tabs.remove(from);
        let onto = if from < onto { onto - 1 } else { onto };
        let here = self.tabs.remove(onto);
        let row = if after {
            Tab::beside(here, incoming)
        } else {
            Tab::beside(incoming, here)
        };
        self.tabs.insert(onto, row);
        self.shown = onto;
        true
    }
}
