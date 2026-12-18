//! A checkout's tabs while it has any: their order, the window holding each, the one each window
//! shows, and whether they're collapsed under the branch's row in the sidebar (`docs/sidebar.md`
//! 5). There's always a tab in it, and the main window shows one of them; a window torn off shows
//! one of those it holds, if it holds any. A checkout with no tab has no group (`BranchUnit`), so
//! nothing is shown on it and nothing is collapsed. Its fields are this file's alone; every change
//! to them is one of its methods, and each keeps every window's tab shown on the same tab, wherever
//! the tabs before it went.

use super::windows::{PerWindow, Win};
use super::{Edge, Tab};

#[derive(Clone, Debug)]
pub(super) struct TabGroup {
    tabs: Vec<Tab>,
    /// The window holding each tab, by its place.
    held: Vec<Win>,
    shown: PerWindow<usize>,
    collapsed: bool,
}

impl TabGroup {
    /// `tab` alone, held by `held` and shown, its row listed.
    pub(super) fn of(tab: Tab, held: Win) -> Self {
        TabGroup {
            tabs: vec![tab],
            held: vec![held],
            shown: PerWindow::new(0),
            collapsed: false,
        }
    }

    /// `tabs` as they were kept, each held by the window beside it, the one at `shown` shown in
    /// the main window, or the last when there's none there, `collapsed` or not: none with no
    /// tab.
    pub(super) fn kept(tabs: Vec<(Tab, Win)>, shown: usize, collapsed: bool) -> Option<Self> {
        let last = tabs.len().checked_sub(1)?;
        let (tabs, held) = tabs.into_iter().unzip();
        Some(TabGroup {
            tabs,
            held,
            shown: PerWindow::new(shown.min(last)),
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

    /// The window holding the tab at `at`.
    pub(super) fn held(&self, at: usize) -> Option<Win> {
        self.held.get(at).copied()
    }

    /// The window holding each tab, by its place.
    pub(super) fn holders(&self) -> &[Win] {
        &self.held
    }

    /// The tab at `at` is held by `by` from now on. False when there's none.
    pub(super) fn hold(&mut self, at: usize, by: Win) -> bool {
        let Some(held) = self.held.get_mut(at) else {
            return false;
        };
        *held = by;
        true
    }

    /// Whether `by` lists the tab at `at`: the main window lists them all.
    fn lists(&self, by: Win, at: usize) -> bool {
        at < self.tabs.len() && (by == Win::Main || self.held[at] == by)
    }

    /// The place of the tab `by` shows: the main window always shows one; a window torn off
    /// shows the one it chose, while it still holds it, or else the first it holds, and none
    /// while it holds none.
    pub(super) fn shown(&self, by: Win) -> Option<usize> {
        let chosen = self.shown.chosen(by).filter(|at| self.lists(by, *at));
        chosen.or_else(|| (0..self.tabs.len()).find(|at| self.lists(by, *at)))
    }

    /// `by` shows the tab at `at`; with none there that it lists, the one shown stays.
    pub(super) fn show(&mut self, by: Win, at: usize) {
        if self.lists(by, at) {
            self.shown.set(by, at);
        }
    }

    /// The window torn off with `number` closed: what it chose goes with it.
    pub(super) fn forget(&mut self, number: u64) {
        self.shown.forget(number);
    }

    pub(super) fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    /// Collapses the tabs under their branch's row, or lists them again.
    pub(super) fn toggle_collapsed(&mut self) {
        self.collapsed = !self.collapsed;
    }

    /// Puts `tab`, held by `held`, at `at` among the tabs, or after them, the ones shown left
    /// shown: where it is.
    pub(super) fn insert(&mut self, at: usize, tab: Tab, held: Win) -> usize {
        let at = at.min(self.tabs.len());
        self.tabs.insert(at, tab);
        self.held.insert(at, held);
        for shown in self.shown.each_mut() {
            if *shown >= at {
                *shown += 1;
            }
        }
        at
    }

    /// Puts `tabs`, held by the main window, before the ones it has, the ones shown left shown.
    pub(super) fn prepend(&mut self, tabs: Vec<(Tab, Win)>) {
        let count = tabs.len();
        let (tabs, held): (Vec<_>, Vec<_>) = tabs.into_iter().unzip();
        self.tabs.splice(0..0, tabs);
        self.held.splice(0..0, held);
        for shown in self.shown.each_mut() {
            *shown += count;
        }
    }

    /// Takes the tab at `at` out of the list, every window's tab shown staying shown, or its left
    /// neighbour taking over.
    fn take(&mut self, at: usize) -> (Tab, Win) {
        let taken = (self.tabs.remove(at), self.held.remove(at));
        let count = self.tabs.len();
        for shown in self.shown.each_mut() {
            if *shown > at || *shown >= count {
                *shown = shown.saturating_sub(1);
            }
        }
        taken
    }

    /// The windows showing the tab at `at`, by their place among those that chose one.
    fn showing(&mut self, at: usize) -> Vec<usize> {
        (0..)
            .zip(self.shown.each_mut())
            .filter_map(|(window, shown)| (*shown == at).then_some(window))
            .collect()
    }

    /// The `windows` show the tab at `at` from now on.
    fn show_in(&mut self, windows: &[usize], at: usize) {
        for (window, shown) in (0..).zip(self.shown.each_mut()) {
            if windows.contains(&window) {
                *shown = at;
            }
        }
    }

    /// Closes the tab at `at`, handing it back: the tabs shown stay shown, or their left
    /// neighbour takes over. What's left of the group, which goes with its last tab.
    pub(super) fn without(mut self, at: usize) -> (Option<Self>, Option<Tab>) {
        if at >= self.tabs.len() {
            return (Some(self), None);
        }
        if self.tabs.len() == 1 {
            return (None, self.tabs.pop());
        }
        let (closed, _) = self.take(at);
        (Some(self), Some(closed))
    }

    fn tab_with(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.has_pane(id))
    }

    /// Puts the tab at `from` at `edge` of pane `target`, in whichever tab holds it, and
    /// `by` shows that tab; the tab moved leaves the strip. False when there's no such tab or
    /// pane, or the pane is in the tab moved.
    pub(super) fn drop_tab(&mut self, by: Win, from: usize, target: u64, edge: Edge) -> bool {
        let Some(to) = self.tab_with(target) else {
            return false;
        };
        if from == to || from >= self.tabs.len() {
            return false;
        }
        let showing = self.showing(from);
        let (incoming, _) = self.take(from);
        let to = if from < to { to - 1 } else { to };
        self.tabs[to].place(target, edge, incoming);
        self.show_in(&showing, to);
        self.show(by, to);
        true
    }

    /// Moves pane `id` to `edge` of pane `target`, and `by` shows the tab it's in then. A tab's
    /// only pane moves with its tab.
    pub(super) fn move_pane(&mut self, by: Win, id: u64, target: u64, edge: Edge) -> bool {
        let (Some(from), Some(to)) = (self.tab_with(id), self.tab_with(target)) else {
            return false;
        };
        if id == target {
            return false;
        }
        if matches!(self.tabs[from], Tab::Single(_)) {
            return self.drop_tab(by, from, target, edge);
        }
        let Some(pane) = self.tabs[from].take(id) else {
            return false;
        };
        self.tabs[to].place(target, edge, Tab::Single(pane));
        self.show(by, to);
        true
    }

    /// Takes pane `id` out of its split into a tab of its own at `at` in the strip, held by the
    /// window holding its split, and `by` shows it; a tab's only pane moves its tab there.
    pub(super) fn pane_to_tab(&mut self, by: Win, id: u64, at: usize) -> bool {
        let Some(from) = self.tab_with(id) else {
            return false;
        };
        if matches!(self.tabs[from], Tab::Single(_)) {
            self.move_tab(by, from, at);
            return true;
        }
        let Some(pane) = self.tabs[from].take(id) else {
            return false;
        };
        let held = self.held[from];
        let at = self.insert(at, Tab::Single(pane), held);
        self.show(by, at);
        true
    }

    /// Moves the tab at `from` to where the tab at `to` is, and `by` shows it.
    pub(super) fn move_tab(&mut self, by: Win, from: usize, to: usize) {
        if from >= self.tabs.len() {
            return;
        }
        let showing = self.showing(from);
        let (tab, held) = self.take(from);
        let to = self.insert(to, tab, held);
        self.show_in(&showing, to);
        self.show(by, to);
    }

    /// Joins the tab at `from` to the tab at `onto`, side by side, on its right when
    /// `after`, every column sharing the room evenly, and `by` shows them; the tab joined leaves
    /// the strip, and the pair stays with the window holding the tab it joined. False when either
    /// is missing, or they're the same.
    pub(super) fn join_tabs(&mut self, by: Win, from: usize, onto: usize, after: bool) -> bool {
        let count = self.tabs.len();
        if from == onto || from >= count || onto >= count {
            return false;
        }
        let showing = self.showing(from);
        let (incoming, _) = self.take(from);
        let onto = if from < onto { onto - 1 } else { onto };
        let here = self.tabs.remove(onto);
        let row = if after {
            Tab::beside(here, incoming)
        } else {
            Tab::beside(incoming, here)
        };
        self.tabs.insert(onto, row);
        self.show_in(&showing, onto);
        self.show(by, onto);
        true
    }
}
