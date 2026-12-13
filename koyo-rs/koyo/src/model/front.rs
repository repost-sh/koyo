//! What the window shows where a tab goes, from the top down (`docs/sidebar.md` 11, 11.9): the
//! Settings tab while it's shown; else the pinned page shown, whichever project is; else the loose
//! page the window shows, in the main window the space's; else the selected checkout's tab. What's
//! under the one in front stays where it is, and shows once what's over it goes: `pinned_shown`,
//! `loose_shown` and `shown_checkout_tab` say where the person is under the Settings tab as over
//! it, and what's drawn and lit asks [`Workspace::front`].

use super::{SettingsTab, Tab, Win, Workspace};
use crate::place::Key;

/// What the window shows where a tab goes.
#[derive(Clone, Copy, Debug)]
pub enum Front<'a> {
    /// The Settings tab, over whatever is under it.
    Settings(&'a SettingsTab),
    /// The pinned page at this place among them.
    Pinned(usize),
    /// The loose page at this place among those the window lists.
    Loose(usize),
    /// The selected checkout's tab, as `(project, branch, tab)`: there is one there.
    Checkout((usize, usize, usize)),
}

impl Front<'_> {
    /// The selected checkout's tab in front, as `(project, branch, tab)`, while one is.
    pub fn checkout(self) -> Option<(usize, usize, usize)> {
        match self {
            Front::Checkout(at) => Some(at),
            Front::Settings(_) | Front::Pinned(_) | Front::Loose(_) => None,
        }
    }

    /// The place of the loose page in front among those the window lists, while one is.
    pub fn loose(self) -> Option<usize> {
        match self {
            Front::Loose(at) => Some(at),
            Front::Settings(_) | Front::Pinned(_) | Front::Checkout(_) => None,
        }
    }
}

impl Workspace {
    /// What window `by` shows where a tab goes: none while neither a pinned nor a loose page is
    /// shown and the selected checkout has no tab `by` lists, or no checkout is selected. Only
    /// the main window shows the Settings tab and the pinned pages.
    pub fn front(&self, by: Win) -> Option<Front<'_>> {
        if let Some(settings) = self.settings_shown(by) {
            return Some(Front::Settings(settings));
        }
        if let Some(at) = self.pinned_shown(by) {
            return Some(Front::Pinned(at));
        }
        if let Some(at) = self.loose_shown(by) {
            return Some(Front::Loose(at));
        }
        self.shown_tab(by).map(Front::Checkout)
    }

    /// The tab `by` shows: the one in front, unless that's the Settings tab.
    pub fn tab_shown(&self, by: Win) -> Option<&Tab> {
        match self.front(by)? {
            Front::Settings(_) => None,
            Front::Pinned(at) => Some(&self.apart.pins.tabs.get(at)?.tab),
            Front::Loose(at) => Some(&self.loose_page(by, at)?.tab),
            Front::Checkout(at) => self.tab(at),
        }
    }

    /// The tab `by` shows, to change.
    pub fn tab_shown_mut(&mut self, by: Win) -> Option<&mut Tab> {
        match self.front(by)? {
            Front::Settings(_) => None,
            Front::Pinned(at) => self.pinned_tab_mut(at),
            Front::Loose(at) => self.loose_tab_mut(by, at),
            Front::Checkout(at) => self.tab_mut(at),
        }
    }

    /// The project whose profile the pages of the tab `by` shows keep: the pinned or the loose
    /// page's own, none for one outside any project, and else the project `by` shows.
    pub fn shown_pages_project(&self, by: Win) -> Option<&Key> {
        match self.front(by) {
            Some(Front::Pinned(at)) => self.apart.pins.tabs.get(at)?.project.as_ref(),
            Some(Front::Loose(at)) => self.loose_page(by, at)?.project.as_ref(),
            Some(Front::Settings(_) | Front::Checkout(_)) | None => Some(&self.project(by)?.key),
        }
    }
}
