//! Loose pages (`docs/sidebar.md` 11): pages open in a space that are no project's, listed
//! under the pinned pages and over the open project. Each is filed under a space; a space lists
//! its own, or every space's while the settings share them (`settings::LoosePages`), in the
//! order of their rows. Its own, a space shows again the one it showed last when it's come back
//! to; shared, the one shown stays shown as the space changes, as a pinned one does. A loose
//! page shown is the tab shown in place of the selected checkout's, until a tab of a checkout
//! is; a pinned page shown is shown over both, and the Settings tab, listed after the loose
//! pages, over all of them (`settings_tab.rs`). Only pages are loose; one's `DevTools`, detached,
//! split its tab as they split any page's. A page's tab moves between a checkout's tabs, the
//! loose pages and the pinned ones. A loose page torn off into a window of its own is held by it
//! (`windows/tearing.rs`): that window lists it, and shows it, and the main window goes on listing
//! it, dimmed, as every window it came from in turn does.

use std::collections::BTreeMap;

use super::pinned::Pins;
use super::settings_tab::Settings;
use super::{BranchUnit, Pane, Pinned, Tab, Win, Workspace};
use crate::place::Key;

/// A loose page.
#[derive(Clone, Debug)]
pub struct Loose {
    /// Its page's pane, first, and its `DevTools`' beside it while they're detached.
    pub tab: Tab,
    /// The project whose profile its page keeps, its cookies and sign-ins: the one it was
    /// dragged out of; none for a page opened outside any project.
    pub project: Option<Key>,
}

impl Loose {
    /// What its row is known by wherever it moves: its page's pane.
    pub fn key(&self) -> u64 {
        self.tab.first().id
    }
}

/// A loose page with the space it's filed under, the one it was opened in or brought to, or that
/// took it from a space deleted, and the window holding it: the main window, or one it was torn
/// off into (`windows/tearing.rs`).
#[derive(Clone, Debug)]
struct Filed {
    space: u64,
    page: Loose,
    held: Win,
}

/// The tabs that are no checkout's: the pinned pages, common to every space, the loose ones,
/// each filed under a space, and the Settings tab. A space lists those filed under it, or every
/// one while they're shared; which it lists is only a view, so sharing them and not loses or
/// moves none.
#[derive(Clone, Debug, Default)]
pub(super) struct Apart {
    pub(super) pins: Pins,
    pub(super) settings: Settings,
    /// Every loose page, in the order of their rows in any window that lists them.
    loose: Vec<Filed>,
    /// The loose page each space shows in the main window in place of the selected checkout's
    /// tab, by the space's id: its page's key. Shared, a space may show one filed under another.
    shown: BTreeMap<u64, u64>,
    /// The loose page each window torn off chose to show in place of its checkout's tab, by the
    /// window's number: its page's key.
    torn_shown: BTreeMap<u64, u64>,
    /// The space shown, by its id.
    space: u64,
    /// Whether every space lists every loose page.
    shared: bool,
}

impl Apart {
    /// Window `by` chooses to show the loose page known by `key`: the main window in the space
    /// shown.
    fn choose(&mut self, by: Win, key: u64) {
        match by {
            Win::Main => self.shown.insert(self.space, key),
            Win::Torn(number) => self.torn_shown.insert(number, key),
        };
    }

    /// The loose page window `by` chose to show, by its key: the main window the one the space
    /// shown shows.
    fn chosen(&self, by: Win) -> Option<u64> {
        match by {
            Win::Main => self.shown.get(&self.space).copied(),
            Win::Torn(number) => self.torn_shown.get(&number).copied(),
        }
    }

    /// Neither the Settings tab, a pinned page nor a loose one is what window `by` shows from now
    /// on: the selected checkout's tab is. Only the main window shows the Settings tab and the
    /// pinned pages.
    pub(super) fn leave(&mut self, by: Win) {
        match by {
            Win::Main => {
                self.pins.leave();
                self.settings.leave();
                self.shown.remove(&self.space);
            }
            Win::Torn(number) => {
                self.torn_shown.remove(&number);
            }
        }
    }

    /// No window shows the loose page known by `key` any more: it's gone.
    fn forget_shown(&mut self, key: u64) {
        self.shown.retain(|_, shown| *shown != key);
        self.torn_shown.retain(|_, shown| *shown != key);
    }

    /// Every page that's no checkout's, with the project whose profile it keeps: the pinned,
    /// then the loose ones.
    fn pages(&self) -> impl Iterator<Item = (&Tab, Option<&Key>)> {
        let pinned = (self.pins.tabs.iter()).map(|pinned| (&pinned.tab, pinned.project.as_ref()));
        let loose = self.loose.iter().map(|filed| &filed.page);
        pinned.chain(loose.map(|page| (&page.tab, page.project.as_ref())))
    }

    fn tabs_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        let pinned = self.pins.tabs.iter_mut().map(|pinned| &mut pinned.tab);
        let loose = self.loose.iter_mut().map(|filed| &mut filed.page.tab);
        pinned.chain(loose)
    }
}

impl Workspace {
    /// The space known by `space` is the one shown: its loose pages are the ones listed, and
    /// the one it showed last shows again. Shared, the loose page shown stays shown there, as a
    /// pinned one does, and with none shown, its project's tab shows. Whether that's another
    /// space than was shown.
    pub fn show_pages_of(&mut self, space: u64) -> bool {
        let apart = &mut self.apart;
        let changed = apart.space != space;
        if changed && apart.shared {
            match apart.shown.get(&apart.space).copied() {
                Some(key) => apart.shown.insert(space, key),
                None => apart.shown.remove(&space),
            };
        }
        apart.space = space;
        changed
    }

    /// Every space lists every loose page from now on when `shared`, else each the ones filed
    /// under it. Whether that's a change.
    pub fn share_loose(&mut self, shared: bool) -> bool {
        let changed = self.apart.shared != shared;
        self.apart.shared = shared;
        changed
    }

    /// Whether the page shown stays shown whichever space is: a pinned page, or a loose one
    /// while every space shares them.
    pub fn shown_in_every_space(&self) -> bool {
        let loose = self.loose_shown(Win::Main).is_some();
        self.apart.pins.shown().is_some() || (self.apart.shared && loose)
    }

    /// Whether the space shown lists the loose pages filed under the space known by `space`:
    /// its own, or every space's while they're shared.
    pub fn lists_loose_of(&self, space: u64) -> bool {
        self.apart.shared || space == self.apart.space
    }

    /// The space shown, by its id.
    pub fn space_shown(&self) -> u64 {
        self.apart.space
    }

    /// Every loose page, with the space it's filed under, in the order of their rows: what the
    /// window keeps.
    pub fn loose_filed(&self) -> impl Iterator<Item = (u64, &Loose)> {
        (self.apart.loose.iter()).map(|filed| (filed.space, &filed.page))
    }

    /// The loose page each space shows in the main window, as the space's id and the page's key.
    pub fn loose_shown_by(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.apart.shown.iter().map(|(space, key)| (*space, *key))
    }

    /// Adds `page` to the loose pages, held by window `by` and filed under the space shown, at
    /// `place` among those `by` lists or after them, shown there when `shown`, in place of
    /// whatever was: where it is among them.
    pub fn add_loose(&mut self, by: Win, page: Loose, place: usize, shown: bool) -> usize {
        let key = page.key();
        let space = self.apart.space;
        let at = self.loose_place(by, place);
        let filed = Filed {
            space,
            page,
            held: by,
        };
        self.apart.loose.insert(at, filed);
        let listed = self.loose_at(by, key).unwrap_or_default();
        if shown {
            self.show_loose(by, listed);
        }
        listed
    }

    /// Adds `pages` after every loose page, filed under the space known by `space`, which shows
    /// the one at `shown` in the main window, each held by the window it's paired with: as the
    /// window brings them back.
    pub fn bring_back_loose(&mut self, space: u64, pages: Vec<(Loose, Win)>, shown: Option<usize>) {
        if let Some((page, _)) = shown.and_then(|at| pages.get(at)) {
            self.apart.shown.insert(space, page.key());
        }
        let filed = (pages.into_iter()).map(|(page, held)| Filed { space, page, held });
        self.apart.loose.extend(filed);
    }

    /// The space known by `space` shows the loose page known by `key` once it's shown, as it
    /// did when the window was kept: one filed under another space, which shared pages allow.
    pub fn bring_back_loose_shown(&mut self, space: u64, key: u64) {
        if self.apart.loose.iter().any(|filed| filed.page.key() == key) {
            self.apart.shown.insert(space, key);
        }
    }

    /// Moves the loose page in place `from` to place `to` among those window `by` lists, the
    /// others closing up; the one shown stays shown, and it stays filed where it was. False when
    /// there's no such place.
    pub fn move_loose(&mut self, by: Win, from: usize, to: usize) -> bool {
        let Some(place) = self.loose_listed(by).get(from).copied() else {
            return false;
        };
        let moved = self.apart.loose.remove(place);
        let to = self.loose_place(by, to);
        self.apart.loose.insert(to, moved);
        true
    }

    /// Closes the loose page at `at` of those window `by` lists, handing it back: shown there,
    /// the one before it shows in its place, the one after when it was first, and the selected
    /// checkout's tab when it was the only one.
    pub fn close_loose(&mut self, by: Win, at: usize) -> Option<Loose> {
        self.take_loose(by, at, true)
    }

    /// Takes every loose page filed under the space known by `from`, which is gone: they're
    /// filed under the space known by `to`, after every page, or handed back to close when
    /// there's none to take them.
    pub fn hand_on_loose(&mut self, from: u64, to: Option<u64>) -> Vec<Loose> {
        let apart = &mut self.apart;
        let (gone, kept) = (std::mem::take(&mut apart.loose).into_iter())
            .partition::<Vec<_>, _>(|filed| filed.space == from);
        apart.loose = kept;
        apart.shown.remove(&from);
        match to {
            Some(to) if to != from => {
                let handed = gone.into_iter().map(|filed| Filed { space: to, ..filed });
                apart.loose.extend(handed);
                Vec::new()
            }
            _ => {
                let pages: Vec<Loose> = gone.into_iter().map(|filed| filed.page).collect();
                for page in &pages {
                    apart.forget_shown(page.key());
                }
                pages
            }
        }
    }

    /// Moves the tab at `at`, as `(project, branch, tab)`, among the loose pages window `by`
    /// lists, at `place` or after them, held by `by` and filed under the space shown, and shows
    /// it there. False, and nothing changes, unless its single pane is a page.
    pub fn loosen_tab(&mut self, by: Win, at: (usize, usize, usize), place: usize) -> bool {
        let Some((tab, project)) = self.take_page_tab(at) else {
            return false;
        };
        self.add_loose(by, Loose { tab, project }, place, true);
        true
    }

    /// Moves the loose page at `at` of those window `by` lists to the checkout `to`, as
    /// `(project, branch)`, at `place` among its tabs or after them, held by `by`, and shows it
    /// there. False, and nothing changes, when either isn't there.
    pub fn settle_loose(&mut self, by: Win, at: usize, to: (usize, usize), place: usize) -> bool {
        self.settle(by, to, place, |workspace| {
            Some(workspace.take_loose(by, at, false)?.tab)
        })
    }

    /// Pins the loose page at `at` of those the main window lists at the address `home`, in slot
    /// `place` among the pages pinned already or after them: it goes on showing if it was the tab
    /// shown. Where it is among the pinned.
    pub fn pin_loose(&mut self, at: usize, home: String, place: usize) -> Option<usize> {
        let shown = self.loose_shown(Win::Main) == Some(at);
        let page = self.take_loose(Win::Main, at, false)?;
        let pinned = Pinned {
            tab: page.tab,
            home,
            project: page.project,
            more: serde_json::Map::new(),
        };
        Some(self.add_pinned(pinned, place, shown))
    }

    /// Unpins the page at `at` among the pinned: it's a loose page of the space shown, the main
    /// window's, at `place` among those listed or after them, and shows there. False when there's
    /// none there.
    pub fn loosen_pinned(&mut self, at: usize, place: usize) -> bool {
        let Some(unpinned) = self.remove_pinned(at) else {
            return false;
        };
        let page = Loose {
            tab: unpinned.tab,
            project: unpinned.project,
        };
        self.add_loose(Win::Main, page, place, true);
        true
    }

    /// The first pane that's no checkout's, pinned or loose in any space, that is `found`: its
    /// id, and the project whose profile its page keeps.
    pub fn find_apart(&self, found: impl Fn(&Pane) -> bool) -> Option<(u64, Option<&Key>)> {
        self.apart.pages().find_map(|(tab, project)| {
            let pane = tab.panes().into_iter().find(|pane| found(pane))?;
            Some((pane.id, project))
        })
    }

    /// Every tab there is: the pinned, each space's loose ones, and every checkout's.
    fn tabs(&self) -> impl Iterator<Item = &Tab> {
        self.everywhere().map(|visited| visited.tab)
    }

    /// Every tab there is, to change.
    fn tabs_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        let Workspace {
            apart, projects, ..
        } = self;
        let open = (projects.iter_mut())
            .flat_map(|project| &mut project.branches)
            .flat_map(BranchUnit::tabs_mut);
        apart.tabs_mut().chain(open)
    }

    /// Pane `id`, on whichever checkout it is, among the pinned or among any space's loose
    /// pages.
    pub fn pane(&self, id: u64) -> Option<&Pane> {
        self.tab_holding(id)?
            .panes()
            .into_iter()
            .find(|pane| pane.id == id)
    }

    /// Pane `id`, wherever it is, to change.
    pub fn pane_mut(&mut self, id: u64) -> Option<&mut Pane> {
        self.pane_mut_where(|pane| pane.id == id)
    }

    /// The first pane there is, wherever it is, that is `found`, to change.
    pub fn pane_mut_where(&mut self, found: impl Fn(&Pane) -> bool) -> Option<&mut Pane> {
        let mut panes = self.tabs_mut().flat_map(Tab::panes_mut);
        panes.find(|pane| found(pane))
    }

    /// The tab holding pane `id`, on whichever checkout it is, among the pinned or among any
    /// space's loose pages.
    pub fn tab_holding(&self, id: u64) -> Option<&Tab> {
        self.tabs().find(|tab| tab.has_pane(id))
    }

    /// The tab holding pane `id`, wherever it is, to change.
    pub fn tab_holding_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs_mut().find(|tab| tab.has_pane(id))
    }
}

#[cfg(test)]
mod tests;
mod windows;
