//! A checkout or worktree of a project and the tabs open on it. Its tabs, the one shown and
//! whether they're collapsed in the sidebar are one thing, its tab group (`group.rs`), there
//! while it has a tab: with none, no tab is shown on it and none is collapsed. Of its panes, one
//! at most is its terminal group (`terminal_group.rs`): a group on a tab joining its tabs joins
//! the one it has.

use std::path::Path;

use koyo_git::Worktree;
use koyo_workspace_control::{ContainerState, MoveState, Moving};

use super::group::TabGroup;
use super::windows::Win;
use super::{Content, Edge, Pane, Tab};
use crate::place::{HostId, Listed, Seat, WorktreeId};

/// A checkout or worktree of a project, as its host last reported it; tabs belong to it.
#[derive(Clone, Debug)]
pub struct BranchUnit {
    /// What it's known by, whatever host it's on.
    pub id: WorktreeId,
    /// The host it's on.
    pub host: HostId,
    pub worktree: Worktree,
    /// Its move from its host, while there's one to say (`docs/hosts.md` 6.1).
    pub moving: Option<Moving>,
    /// How its container stands, for a worktree in one on a server (`docs/cloud.md` 6.1); none
    /// for a folder.
    pub container: Option<ContainerState>,
    /// Its tabs, while it has any.
    group: Option<TabGroup>,
}

impl BranchUnit {
    /// The worktree `id`, checked out at `worktree` on `host`, in no container, with no tab
    /// yet.
    pub(crate) fn new(id: WorktreeId, host: HostId, worktree: Worktree) -> Self {
        BranchUnit {
            id,
            host,
            worktree,
            moving: None,
            container: None,
            group: None,
        }
    }

    /// The worktree `host` lists as `listed`, with no tab yet.
    pub(super) fn listed(host: HostId, listed: &Listed) -> Self {
        BranchUnit {
            moving: listed.moving.clone(),
            container: listed.container.clone(),
            ..BranchUnit::new(listed.id.clone(), host, listed.worktree.clone())
        }
    }

    /// Where it is: its host, and its folder there.
    pub fn seat(&self) -> Seat {
        Seat {
            host: self.host,
            path: self.worktree.path.clone(),
        }
    }

    /// Whether its checkout is at `seat`.
    pub fn is_at(&self, seat: &Seat) -> bool {
        self.host == seat.host && self.worktree.path == seat.path
    }

    /// Its folder, if it's on this machine: what needs its files, git or a language server here.
    pub fn local(&self) -> Option<&Path> {
        self.host.is_this().then_some(self.worktree.path.as_path())
    }

    /// Whether it has a container that doesn't run yet, being made or failed: nothing runs in
    /// its checkout until it does.
    pub fn waits_to_run(&self) -> bool {
        self.container.as_ref().is_some_and(|state| *state != ContainerState::Running)
    }

    /// As it is, `host` listing it now as `listed`.
    pub(super) fn reported(self, host: HostId, listed: &Listed) -> Self {
        BranchUnit {
            host,
            worktree: listed.worktree.clone(),
            moving: listed.moving.clone(),
            container: listed.container.clone(),
            ..self
        }
    }

    pub fn is_main(&self) -> bool {
        self.worktree.is_main
    }

    /// Whether it's under way to another host: past waiting for its chats, not yet there.
    pub fn is_under_way(&self) -> bool {
        self.moving.as_ref().is_some_and(Moving::under_way)
    }

    /// Whether a move of it waits for its chats or is under way: its terminals' tabs stay as
    /// their terminals end, each to get a new shell, or its chat's CLI again, where it arrives
    /// (`docs/hosts.md` H2, 4.1), and its chats in a CLI start nothing.
    pub fn is_moving(&self) -> bool {
        (self.moving.as_ref()).is_some_and(|moving| {
            matches!(moving.state, MoveState::Waiting { .. } | MoveState::Moving { .. })
        })
    }

    /// Its tabs, in order: none while it has none.
    pub fn tabs(&self) -> &[Tab] {
        self.group.as_ref().map(TabGroup::tabs).unwrap_or_default()
    }

    /// Its tabs, each to change where it is: none joins or leaves.
    pub fn tabs_mut(&mut self) -> &mut [Tab] {
        self.group.as_mut().map(TabGroup::tabs_mut).unwrap_or_default()
    }

    /// The place among its tabs of the tab `by` shows on it: none while it has no tab, or none
    /// `by` holds.
    pub fn shown(&self, by: Win) -> Option<usize> {
        self.group.as_ref()?.shown(by)
    }

    /// The tab `by` shows on it: none while it has no tab, or none `by` holds.
    pub fn shown_tab(&self, by: Win) -> Option<&Tab> {
        let group = self.group.as_ref()?;
        group.tabs().get(group.shown(by)?)
    }

    /// `by` shows the tab at `at`; with none there that it lists, the one shown stays.
    pub fn show(&mut self, by: Win, at: usize) {
        if let Some(group) = &mut self.group {
            group.show(by, at);
        }
    }

    /// The window holding the tab at `at`.
    pub fn held(&self, at: usize) -> Option<Win> {
        self.group.as_ref()?.held(at)
    }

    /// The window holding each of its tabs, by their places.
    pub fn holders(&self) -> &[Win] {
        self.group
            .as_ref()
            .map(TabGroup::holders)
            .unwrap_or_default()
    }

    /// The tab at `at` is held by `by` from now on. False when there's none.
    pub fn hold(&mut self, at: usize, by: Win) -> bool {
        self.group.as_mut().is_some_and(|group| group.hold(at, by))
    }

    /// `by` holds every tab on it from now on.
    pub(super) fn hold_every(&mut self, by: Win) {
        for at in 0..self.tabs().len() {
            self.hold(at, by);
        }
    }

    /// `by` shows on it the tab `from` shows.
    pub(super) fn show_as(&mut self, from: Win, by: Win) {
        if let Some(shown) = self.shown(from) {
            self.show(by, shown);
        }
    }

    /// The window torn off with `number` closed: the tab it showed here goes with it.
    pub(super) fn forget(&mut self, number: u64) {
        if let Some(group) = &mut self.group {
            group.forget(number);
        }
    }

    /// Whether its tabs are collapsed under its row in the sidebar: never with no tab.
    pub fn is_collapsed(&self) -> bool {
        self.group.as_ref().is_some_and(TabGroup::is_collapsed)
    }

    /// Collapses its tabs under its row in the sidebar, or lists them again. False, with
    /// nothing changed, while it has no tab to collapse.
    pub fn toggle_collapsed(&mut self) -> bool {
        self.group.as_mut().map(TabGroup::toggle_collapsed).is_some()
    }

    /// Whether it holds a tab the person opened: any but the launcher a branch shown with no tab
    /// has.
    pub fn holds_opened_tab(&self) -> bool {
        self.tabs().iter().any(|tab| !is_launcher(tab))
    }

    /// Puts `tab`, held by `held`, after its tabs, the ones shown left shown; its first tab is
    /// the one shown. Where it is among them.
    pub fn push(&mut self, tab: Tab, held: Win) -> usize {
        self.insert(usize::MAX, tab, held)
    }

    /// Opens `tab` where the person sees it in window `by`, which holds it, and shows it there:
    /// in the place of the launcher pane they're in, when `tab` is a pane alone that isn't a
    /// launcher of its own, as what's picked in a launcher takes its place; otherwise at `at`
    /// among its tabs, or after them. Where it is among them.
    pub fn open(&mut self, by: Win, at: usize, tab: Tab) -> usize {
        let tab = match self.join_group(tab) {
            Ok(tab) => tab,
            Err(group) => {
                self.show(by, group);
                return group;
            }
        };
        let at = match tab {
            Tab::Single(pane) if !matches!(pane.content, Content::Launcher) => {
                match self.launcher_entered(by) {
                    Some(shown) => self.fill_launcher(shown, pane),
                    None => self.insert(at, Tab::Single(pane), by),
                }
            }
            tab => self.insert(at, tab, by),
        };
        self.show(by, at);
        at
    }

    /// Whether the person is in a launcher pane on a side of a split, in the tab `by` shows: a
    /// place they made beside what's there, which what they pick in it takes.
    pub fn in_split_launcher(&self, by: Win) -> bool {
        (self.launcher_entered(by)).is_some_and(|at| matches!(self.tabs()[at], Tab::Split(_)))
    }

    /// The place of the tab `by` shows when the person is in a launcher pane of it.
    fn launcher_entered(&self, by: Win) -> Option<usize> {
        let shown = self.shown(by)?;
        let tab = self.tabs().get(shown)?;
        matches!(tab.current().content, Content::Launcher).then_some(shown)
    }

    /// Puts `pane` in the place of the launcher pane the person is in, in the tab at `shown`
    /// (`launcher_entered`), the person in it from then on: the tab's place.
    fn fill_launcher(&mut self, shown: usize, pane: Pane) -> usize {
        let tab = &mut self.tabs_mut()[shown];
        let current = tab.current().id;
        if let Some(slot) = (tab.panes_mut().into_iter()).find(|slot| slot.id == current) {
            *slot = Pane {
                entered_at: slot.entered_at,
                ..pane
            };
        }
        shown
    }

    /// Puts `tab`, held by `held`, at `at` among its tabs, or after them, the ones shown left
    /// shown; its first tab is the one shown. While its only tab is a launcher held by the same
    /// window, a tab that isn't one takes its place: a branch with no tab has a launcher
    /// (`Shared::launcher_on_empty_branch`) until it gets one. Where it is among them.
    /// A terminal group on `tab` joins the one it has, if it has one, the group's terminals
    /// after its own.
    pub fn insert(&mut self, at: usize, tab: Tab, held: Win) -> usize {
        let tab = match self.join_group(tab) {
            Ok(tab) => tab,
            Err(group) => return group,
        };
        let lone_launcher = matches!(self.tabs(), [only] if is_launcher(only));
        if lone_launcher && self.held(0) == Some(held) && !is_launcher(&tab) {
            self.tabs_mut()[0] = tab;
            return 0;
        }
        if let Some(group) = &mut self.group {
            group.insert(at, tab, held)
        } else {
            self.group = Some(TabGroup::of(tab, held));
            0
        }
    }

    /// Brings back `tabs` as the window kept them, before any opened on it meanwhile, which
    /// stay as they are, the one shown too; in place of a launcher it had for having none. With
    /// none opened meanwhile, the one at `shown` is shown, and they're `collapsed` or not as they
    /// were. Their terminal group joins the one opened meanwhile, if one was.
    pub(crate) fn restore(&mut self, tabs: Vec<(Tab, Win)>, shown: usize, collapsed: bool) {
        let tabs: Vec<(Tab, Win)> = (tabs.into_iter())
            .filter_map(|(tab, held)| Some((self.join_group(tab).ok()?, held)))
            .collect();
        let lone_launcher = matches!(self.tabs(), [only] if is_launcher(only));
        match &mut self.group {
            Some(group) if !lone_launcher => group.prepend(tabs),
            _ => self.group = TabGroup::kept(tabs, shown, collapsed),
        }
    }

    /// Closes the tab at `at`, handing it back: the one shown stays shown, or its left
    /// neighbour takes over. With its last tab closed it has none, collapsed or shown.
    pub(super) fn close(&mut self, at: usize) -> Option<Tab> {
        let (left, closed) = self.group.take()?.without(at);
        self.group = left;
        closed
    }

    /// The tab holding pane `id`.
    pub fn tab_with(&self, id: u64) -> Option<usize> {
        self.tabs().iter().position(|tab| tab.has_pane(id))
    }

    /// Pane `id`, in whichever tab holds it.
    pub fn pane(&self, id: u64) -> Option<&Pane> {
        let tab = &self.tabs()[self.tab_with(id)?];
        tab.panes().into_iter().find(|pane| pane.id == id)
    }

    /// Pane `id`, in whichever tab holds it, to change.
    pub fn pane_mut(&mut self, id: u64) -> Option<&mut Pane> {
        let at = self.tab_with(id)?;
        self.tabs_mut()[at]
            .panes_mut()
            .into_iter()
            .find(|pane| pane.id == id)
    }

    /// Puts the tab at `from` at `edge` of pane `target`, in whichever tab holds it, and
    /// `by` shows that tab; the tab moved leaves the strip. False when there's no such tab or
    /// pane, or the pane is in the tab moved.
    pub fn drop_tab(&mut self, by: Win, from: usize, target: u64, edge: Edge) -> bool {
        let group = self.group.as_mut();
        group.is_some_and(|group| group.drop_tab(by, from, target, edge))
    }

    /// Moves pane `id` to `edge` of pane `target`, and `by` shows the tab it's in then. A tab's
    /// only pane moves with its tab.
    pub fn move_pane(&mut self, by: Win, id: u64, target: u64, edge: Edge) -> bool {
        let group = self.group.as_mut();
        group.is_some_and(|group| group.move_pane(by, id, target, edge))
    }

    /// Takes pane `id` out of its split into a tab of its own at `at` in the strip, and
    /// `by` shows it; a tab's only pane moves its tab there.
    pub fn pane_to_tab(&mut self, by: Win, id: u64, at: usize) -> bool {
        let group = self.group.as_mut();
        group.is_some_and(|group| group.pane_to_tab(by, id, at))
    }

    /// Moves the tab at `from` to where the tab at `to` is, and `by` shows it.
    pub fn move_tab(&mut self, by: Win, from: usize, to: usize) {
        if let Some(group) = &mut self.group {
            group.move_tab(by, from, to);
        }
    }

    /// Joins the tab at `from` to the tab at `onto`, side by side, on its right when
    /// `after`, every column sharing the room evenly, and `by` shows them; the tab joined leaves
    /// the strip. False when either is missing, or they're the same.
    pub fn join_tabs(&mut self, by: Win, from: usize, onto: usize, after: bool) -> bool {
        let group = self.group.as_mut();
        group.is_some_and(|group| group.join_tabs(by, from, onto, after))
    }

    /// Closes pane `id`: out of its split, or with its tab when it's the tab's only pane.
    /// Whether it was there.
    pub fn close_pane(&mut self, id: u64) -> bool {
        let Some(at) = self.tab_with(id) else {
            return false;
        };
        if self.tabs_mut()[at].take(id).is_none() {
            self.close(at);
        }
        true
    }
}

/// Whether `tab` is a launcher pane alone.
fn is_launcher(tab: &Tab) -> bool {
    matches!(tab, Tab::Single(pane) if matches!(pane.content, Content::Launcher))
}

#[cfg(test)]
mod tests {
    use crate::model::{BranchUnit, Edge, NewPane, Pane, Tab, Win};

    /// A checkout with `count` chat tabs, the last one shown, and their panes' ids.
    fn unit(count: usize) -> (BranchUnit, Vec<u64>) {
        let worktree = koyo_git::Worktree {
            path: "/work/moves".into(),
            head: koyo_git::Head::Detached("abc".into()),
            is_main: true,
        };
        let seat = crate::place::Seat::here("/work/moves");
        let mut unit = BranchUnit::new(seat.stand_in_id(), seat.host, worktree);
        let panes: Vec<Pane> = (0..count)
            .map(|_| Pane::new(NewPane::Chat).unwrap())
            .collect();
        let ids = panes.iter().map(|pane| pane.id).collect();
        for pane in panes {
            let at = unit.push(Tab::Single(pane), Win::Main);
            unit.show(Win::Main, at);
        }
        (unit, ids)
    }

    fn layout(unit: &BranchUnit) -> Vec<Vec<u64>> {
        let tabs = unit.tabs().iter();
        tabs.map(|tab| tab.panes().iter().map(|pane| pane.id).collect())
            .collect()
    }

    #[test]
    fn a_tab_dropped_on_a_pane_splits_with_it_and_leaves_the_strip() {
        let (mut unit, ids) = unit(3);
        assert!(unit.drop_tab(Win::Main, 0, ids[2], Edge::Right));
        assert_eq!(layout(&unit), [vec![ids[1]], vec![ids[2], ids[0]]]);
        assert_eq!(unit.shown(Win::Main), Some(1), "the split shows");
        assert!(
            !unit.drop_tab(Win::Main, 1, ids[0], Edge::Left),
            "not on itself"
        );
    }

    #[test]
    fn a_pane_moves_between_splits_and_out_into_a_tab_of_its_own() {
        let (mut unit, ids) = unit(3);
        unit.drop_tab(Win::Main, 1, ids[0], Edge::Bottom);
        assert!(unit.move_pane(Win::Main, ids[1], ids[2], Edge::Left));
        assert_eq!(layout(&unit), [vec![ids[0]], vec![ids[1], ids[2]]]);
        assert_eq!(unit.shown(Win::Main), Some(1));
        assert!(unit.pane_to_tab(Win::Main, ids[2], 0));
        assert_eq!(layout(&unit), [vec![ids[2]], vec![ids[0]], vec![ids[1]]]);
        assert_eq!(unit.shown(Win::Main), Some(0));
    }

    #[test]
    fn a_tab_dropped_on_another_joins_it_side_by_side_on_the_side_it_was_held() {
        let (mut unit, ids) = unit(4);
        assert!(unit.join_tabs(Win::Main, 0, 2, true));
        assert_eq!(
            layout(&unit),
            [vec![ids[1]], vec![ids[2], ids[0]], vec![ids[3]]]
        );
        assert_eq!(unit.shown(Win::Main), Some(1), "the pair shows");
        assert!(unit.join_tabs(Win::Main, 2, 1, false));
        assert_eq!(layout(&unit), [vec![ids[1]], vec![ids[3], ids[2], ids[0]]]);
        let Tab::Split(row) = &unit.tabs()[1] else {
            panic!("a split");
        };
        assert!(
            (row.ratio - 1. / 3.).abs() < f32::EPSILON,
            "columns share evenly"
        );
        assert!(!unit.join_tabs(Win::Main, 1, 1, true), "not with itself");
        assert!(
            !unit.join_tabs(Win::Main, 0, 5, true),
            "not with a tab that isn't there"
        );
    }

    #[test]
    fn closing_a_pane_closes_its_tab_only_when_it_was_alone() {
        let (mut unit, ids) = unit(3);
        unit.drop_tab(Win::Main, 2, ids[1], Edge::Top);
        unit.close_pane(ids[2]);
        assert_eq!(layout(&unit), [vec![ids[0]], vec![ids[1]]]);
        unit.close_pane(ids[1]);
        assert_eq!(layout(&unit), [vec![ids[0]]]);
        unit.move_tab(Win::Main, 0, 5);
        assert_eq!(layout(&unit), [vec![ids[0]]]);
    }

    #[test]
    fn a_branch_with_no_tab_shows_none_and_has_none_collapsed() {
        let (mut unit, ids) = unit(2);
        assert!(unit.toggle_collapsed());
        assert!(unit.is_collapsed());
        unit.close_pane(ids[0]);
        assert_eq!(unit.shown(Win::Main), Some(0), "the tab left is shown");
        assert!(unit.is_collapsed(), "collapsed while a tab is left");
        unit.close_pane(ids[1]);
        assert_eq!((unit.shown(Win::Main), unit.is_collapsed()), (None, false));
        assert!(!unit.toggle_collapsed(), "none to collapse");
        assert!(!unit.is_collapsed());
        unit.push(Tab::Single(Pane::new(NewPane::Chat).unwrap()), Win::Main);
        assert_eq!(
            (unit.shown(Win::Main), unit.is_collapsed()),
            (Some(0), false),
            "listed"
        );
    }
}
