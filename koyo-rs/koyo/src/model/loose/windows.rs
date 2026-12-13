//! Which loose pages each window lists and shows, and which window holds each: the main window
//! lists the space shown's, whichever window holds them, and a window torn off those it holds and
//! those the windows torn off it hold (`windows/tearing.rs`).

use super::{Filed, Loose, Tab, Win, Workspace};

impl Workspace {
    /// The places among every loose page of those window `by` lists, in the order of their rows:
    /// the main window those filed under the space shown, or every space's while they're shared,
    /// whichever window holds them; a window torn off those it holds and those windows torn off
    /// it hold, whatever space they're filed under.
    pub(super) fn loose_listed(&self, by: Win) -> Vec<usize> {
        let apart = &self.apart;
        let lists = |filed: &Filed| match by {
            Win::Main => apart.shared || filed.space == apart.space,
            Win::Torn(_) => self.within(filed.held, by),
        };
        (apart.loose.iter().enumerate())
            .filter(|(_, filed)| lists(filed))
            .map(|(place, _)| place)
            .collect()
    }

    /// The place among every loose page of the one window `by` lists at `at`, or the one after
    /// the last it lists when there's none there: where a page put at `at` goes.
    pub(super) fn loose_place(&self, by: Win, at: usize) -> usize {
        let listed = self.loose_listed(by);
        match listed.get(at) {
            Some(place) => *place,
            None => (listed.last()).map_or(self.apart.loose.len(), |last| last + 1),
        }
    }

    /// The loose page window `by` shows, by its place among those it lists, a pinned page over it
    /// or not: the main window the one the space shown shows, whichever window holds it; a window
    /// torn off the one it chose while it holds that, and else the first it holds, while it chose
    /// one.
    pub(super) fn loose_under(&self, by: Win) -> Option<usize> {
        let chosen = self.apart.chosen(by)?;
        let listed = self.loose_listed(by);
        let is = |place: &usize| self.apart.loose[*place].page.key() == chosen;
        if by == Win::Main {
            return listed.iter().position(is);
        }
        let held = |place: &usize| self.apart.loose[*place].held == by;
        (listed.iter().position(|place| held(place) && is(place)))
            .or_else(|| listed.iter().position(held))
    }

    /// Takes the loose page window `by` lists at `at` out, and no window shows it. Shown by `by`,
    /// the one before it shows in its place when `closed`, or the one after when it was the
    /// first; taken elsewhere, none does.
    pub(super) fn take_loose(&mut self, by: Win, at: usize, closed: bool) -> Option<Loose> {
        let place = *self.loose_listed(by).get(at)?;
        let shown = self.loose_under(by) == Some(at);
        let taken = self.apart.loose.remove(place).page;
        self.apart.forget_shown(taken.key());
        let next = self.loose_listed(by).get(at.saturating_sub(1)).copied();
        if let Some(next) = next.filter(|_| shown && closed) {
            let key = self.apart.loose[next].page.key();
            self.apart.choose(by, key);
        }
        Some(taken)
    }

    /// The loose pages window `by` lists, in the order of their rows: the main window the space
    /// shown's, a window torn off those it holds and those windows torn off it hold.
    pub fn loose(&self, by: Win) -> Vec<&Loose> {
        (self.loose_listed(by).into_iter())
            .map(|place| &self.apart.loose[place].page)
            .collect()
    }

    /// The loose page that's the tab `by` shows, by its place among those it lists: none while a
    /// pinned page is shown over it. The Settings tab over it, it's still this one.
    pub fn loose_shown(&self, by: Win) -> Option<usize> {
        let over = self.pinned_shown(by).is_some();
        self.loose_under(by).filter(|_| !over)
    }

    /// Where the loose page known by `key` is among those window `by` lists.
    pub fn loose_at(&self, by: Win, key: u64) -> Option<usize> {
        (self.loose_listed(by).into_iter())
            .position(|place| self.apart.loose[place].page.key() == key)
    }

    /// The window holding the loose page known by `key`, while it's open.
    pub fn loose_holder(&self, key: u64) -> Option<Win> {
        let mut loose = self.apart.loose.iter();
        loose
            .find(|filed| filed.page.key() == key)
            .map(|filed| filed.held)
    }

    /// The loose page window `by` lists at `at`.
    pub(in crate::model) fn loose_page(&self, by: Win, at: usize) -> Option<&Loose> {
        let place = *self.loose_listed(by).get(at)?;
        Some(&self.apart.loose[place].page)
    }

    /// The tab of the loose page window `by` lists at `at`, to change.
    pub(in crate::model) fn loose_tab_mut(&mut self, by: Win, at: usize) -> Option<&mut Tab> {
        let place = *self.loose_listed(by).get(at)?;
        Some(&mut self.apart.loose.get_mut(place)?.page.tab)
    }

    /// The tab window `by` shows in place of the selected checkout's, if a pinned or a loose page
    /// is, the Settings tab over it or not: the pinned page shown, else the loose page `by` shows.
    pub(in crate::model) fn apart_tab(&self, by: Win) -> Option<&Tab> {
        let pinned = || Some(&self.apart.pins.tabs.get(self.pinned_shown(by)?)?.tab);
        let loose = || Some(&self.loose_page(by, self.loose_under(by)?)?.tab);
        pinned().or_else(loose)
    }

    /// How many loose pages window `by` holds.
    pub(in crate::model) fn loose_held(&self, by: Win) -> usize {
        (self.apart.loose.iter())
            .filter(|filed| filed.held == by)
            .count()
    }

    /// The loose page known by `key` is held by window `by` from now on, which shows it when
    /// `shown`. False when there's no such page.
    pub(in crate::model) fn hold_loose(&mut self, key: u64, by: Win, shown: bool) -> bool {
        let mut loose = self.apart.loose.iter_mut();
        let Some(filed) = loose.find(|filed| filed.page.key() == key) else {
            return false;
        };
        filed.held = by;
        if shown {
            self.apart.choose(by, key);
        }
        true
    }

    /// Every loose page window `from` holds is window `to`'s from now on, where it was.
    pub(in crate::model) fn give_back_loose(&mut self, from: Win, to: Win) {
        for filed in self
            .apart
            .loose
            .iter_mut()
            .filter(|filed| filed.held == from)
        {
            filed.held = to;
        }
    }

    /// The window torn off with `number` closed: the loose page it chose goes with it.
    pub(in crate::model) fn forget_loose_window(&mut self, number: u64) {
        self.apart.torn_shown.remove(&number);
    }

    /// Window `by` shows the loose page at `at` of those it lists, in place of the selected
    /// checkout's tab, and the main window in place of a pinned page or the Settings tab too.
    /// False when there's none there.
    pub fn show_loose(&mut self, by: Win, at: usize) -> bool {
        let Some(key) = self.loose_page(by, at).map(Loose::key) else {
            return false;
        };
        if by == Win::Main {
            self.apart.pins.leave();
            self.apart.settings.leave();
        }
        self.apart.choose(by, key);
        true
    }
}
