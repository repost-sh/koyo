//! What a person did that the new-tab launcher offers again (`docs/new-tab.md`): the pages browser
//! tabs showed, the searches made, what was said to chats and the commands run in terminals. Each
//! is kept with its latest uses, how each came about and where, and what was typed before each was
//! picked from the launcher, ranked as Firefox's address bar ranks its places (`rank`). One history
//! for every project, those used in the checkout at hand ranked higher. It's kept in a file in the
//! app's data folder, written a moment after a change (`kept_file`).

mod address;
mod carry;
mod icons;
mod rank;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};

pub use address::{display_url, host, same_page_key};
pub use icons::{icon, keep_icon, observe_icons, read_icons};
#[cfg(test)]
pub use icons::keep_icons_in;
pub use rank::{Found, Origins, match_words};

use crate::blocking::Blocking;
use crate::kept_file::{self, KeptFile};
use crate::place::before::Naming;
use crate::place::{Key, WorktreeId};
use crate::settings;

/// What the file is called, in the app's data folder.
const FILE: &str = "history.json";
/// How long after a change the history is written, with whatever else changed meanwhile.
const SAVE_DELAY: Duration = Duration::from_secs(1);
/// The most uses an entry keeps; its frecency samples them (`rank`).
pub(crate) const SAMPLED: usize = 10;
/// The most checkouts and projects an entry remembers being used in.
const PLACES: usize = 4;
/// The longest a message is kept, in characters: one longer is a document, not a thing to say
/// again.
const LONGEST: usize = 2000;
/// How many entries of each kind are kept: past that, the least frecent go.
const KEPT_PAGES: usize = 5000;
const KEPT_WORDS: usize = 1000;
/// How many inputs picked from are learned; past that, the least used are forgotten.
const KEPT_LEARNED: usize = 1000;

/// What an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A page a browser tab showed, by its address.
    Page,
    /// Words searched for from the launcher or a browser tab's address.
    Search,
    /// A message said to a chat.
    Prompt,
    /// A command run in a terminal from the launcher.
    Command,
}

/// How a use came about, which weighs on how much it counts (`rank::weight`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum How {
    /// Typed, or picked from the launcher: the person asked for it by name.
    Typed,
    /// A link followed, or a page that went on to another.
    Followed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Use {
    /// When, in seconds since 1970.
    pub at: i64,
    pub how: How,
}

/// Something done, as it's suggested again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub kind: Kind,
    /// The page's address, or the words.
    pub text: String,
    /// A page's title; empty for words, and for a page that has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The latest uses, oldest first, at most [`SAMPLED`].
    pub uses: Vec<Use>,
    /// How many times it was used in all.
    pub count: u32,
    /// The worktrees it was used in lately, by their ids, and their projects, by their keys, the
    /// latest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktrees: Vec<WorktreeId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<Key>,
}

impl Entry {
    /// When it was last used.
    pub fn last_used(&self) -> i64 {
        self.uses.last().map_or(0, |used| used.at)
    }
}

/// What was typed before an entry was picked from the launcher: typing it again offers that entry
/// first, as Firefox's adaptive history does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Learned {
    pub kind: Kind,
    /// What was typed, lowercased.
    pub input: String,
    /// The entry picked, by its text.
    pub text: String,
    /// How much it was picked: a pick adds one to nine tenths of what it was.
    pub uses: f32,
    /// When it was last picked, in seconds since 1970: it fades as days pass (`rank::faded`).
    pub at: i64,
}

/// Where something was done: the worktree, and its project; neither for a page outside any
/// worktree, a pinned or a loose one, which has its project only when it keeps one's profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub worktree: Option<WorktreeId>,
    pub project: Option<Key>,
}

/// The history, written as its entries and what was learned, and where it's kept.
#[derive(Default, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    entries: Vec<Entry>,
    #[serde(default)]
    learned: Vec<Learned>,
    /// The project each worktree listed belongs to, by its key.
    #[serde(skip)]
    projects: HashMap<WorktreeId, Key>,
    /// Where it's kept, if the app has a folder to keep it in.
    #[serde(skip)]
    file: KeptFile,
}

impl Global for History {}

/// The time now, in seconds since 1970.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// Reads the history from the app's data folder, carried over with what `naming` names if it's
/// kept as the builds before kept it; tests keep theirs in memory.
pub fn init(cx: &mut App, naming: &Naming<'_>, may: Blocking<'_>) {
    let path = settings::data_dir()
        .filter(|_| !cfg!(test))
        .map(|data| data.join(FILE));
    let read = (path.as_deref()).and_then(|path| read(path, naming, may));
    let history = History {
        file: KeptFile::new(path),
        ..read.unwrap_or_default()
    };
    cx.set_global(history);
    icons::init(cx);
    kept_file::write_on_quit(cx, due);
}

/// The history kept at `path`, carried over first with what `naming` names if it's kept as the
/// builds before kept it (`carry`).
fn read(path: &Path, naming: &Naming<'_>, may: Blocking<'_>) -> Option<History> {
    kept_file::read_carrying(path, |value| carry::carried(value, naming), may)
}

/// Where to write the history, and its JSON, if a write is due, which then no longer is.
fn due(cx: &mut App) -> Option<(PathBuf, Vec<u8>)> {
    let history = cx.global_mut::<History>();
    Some((history.file.take_due()?, kept_file::encode(history)?))
}

/// The history, to read.
pub fn get(cx: &App) -> &History {
    cx.global::<History>()
}

/// Changes the history with `change`, and writes it a moment later, with the changes made
/// meanwhile: changes as steady as a page's can't put the write off for good.
fn update(cx: &mut App, change: impl FnOnce(&mut History)) {
    if cx.try_global::<History>().is_none() {
        return;
    }
    let history = cx.global_mut::<History>();
    change(history);
    if history.file.changed() {
        kept_file::write_later(cx, SAVE_DELAY, due);
    }
}

/// A browser tab loaded the page at `url`, titled `title`, in `place`, having come `how`: a
/// visit. Only web pages and files are kept, not the engine's own.
pub fn visited(url: &str, title: &str, how: How, place: &Place, cx: &mut App) {
    if !kept_page(url) {
        return;
    }
    update(cx, |history| {
        let entry = history.used(Kind::Page, url, how, place);
        if !title.is_empty() {
            title.clone_into(&mut entry.title);
        }
    });
}

/// The page at `url` is titled `title` now, as a tab shows it again or its title changes: no
/// visit, as Firefox counts none for a reload or its session history.
pub fn retitled(url: &str, title: &str, cx: &mut App) {
    let stale = cx.try_global::<History>().is_some_and(|history| {
        !title.is_empty()
            && history
                .of(Kind::Page)
                .any(|entry| entry.text == url && entry.title != title)
    });
    if stale {
        update(cx, |history| {
            if let Some(entry) = history.find_mut(Kind::Page, url) {
                title.clone_into(&mut entry.title);
            }
        });
    }
}

/// Tells the history the worktrees listed, each with its project's key, so what's done in a
/// worktree is known to its project too.
pub fn know_checkouts(checkouts: impl IntoIterator<Item = (WorktreeId, Key)>, cx: &mut App) {
    if let Some(history) = cx.try_global::<History>() {
        let projects: HashMap<WorktreeId, Key> = checkouts.into_iter().collect();
        if history.projects != projects {
            cx.global_mut::<History>().projects = projects;
        }
    }
}

/// Where something done in the worktree `worktree` was done.
pub fn place_of(worktree: &WorktreeId, cx: &App) -> Place {
    let project = cx
        .try_global::<History>()
        .and_then(|history| history.projects.get(worktree));
    Place {
        worktree: Some(worktree.clone()),
        project: project.cloned(),
    }
}

/// Whether a page at `url` is one to remember: pages on the web and files, not the engine's own.
fn kept_page(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (crate::browser::LINK_SCHEMES.iter())
        .filter(|scheme| **scheme != "about:")
        .any(|scheme| lower.starts_with(scheme))
}

/// Words `text` were said, searched or run, as `kind`, in `place`.
pub fn used(kind: Kind, text: &str, place: &Place, cx: &mut App) {
    let text = text.trim();
    if text.is_empty() || kind == Kind::Page {
        return;
    }
    let text: String = text.chars().take(LONGEST).collect();
    update(cx, |history| {
        history.used(kind, &text, How::Typed, place);
    });
}

/// The person typed `input` in the launcher and picked the entry of `kind` with `text`.
pub fn picked(kind: Kind, input: &str, text: &str, cx: &mut App) {
    let input = input.trim().to_lowercase();
    if input.is_empty() {
        return;
    }
    update(cx, |history| history.learn(kind, input, text, now()));
}

/// Forgets the entry of `kind` with `text`, and what was learned of it.
pub fn remove(kind: Kind, text: &str, cx: &mut App) {
    update(cx, |history| {
        history
            .entries
            .retain(|entry| !(entry.kind == kind && entry.text == text));
        history
            .learned
            .retain(|learned| !(learned.kind == kind && learned.text == text));
    });
}

/// Forgets the pages and searches, as clearing the browser's data does.
pub fn clear_browsing(cx: &mut App) {
    update(cx, |history| {
        let browsing = |kind: Kind| matches!(kind, Kind::Page | Kind::Search);
        history.entries.retain(|entry| !browsing(entry.kind));
        history.learned.retain(|learned| !browsing(learned.kind));
    });
    icons::clear(cx);
}

impl History {
    /// Every entry of `kind`.
    pub fn of(&self, kind: Kind) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries.iter().filter(move |entry| entry.kind == kind)
    }

    fn find_mut(&mut self, kind: Kind, text: &str) -> Option<&mut Entry> {
        (self.entries.iter_mut()).find(|entry| entry.kind == kind && entry.text == text)
    }

    /// Notes a use of the entry of `kind` with `text`, made now if it's new, and gives it back.
    fn used(&mut self, kind: Kind, text: &str, how: How, place: &Place) -> &mut Entry {
        self.used_at(kind, text, Use { at: now(), how }, place)
    }

    fn used_at(&mut self, kind: Kind, text: &str, used: Use, place: &Place) -> &mut Entry {
        let found = self
            .entries
            .iter()
            .position(|entry| entry.kind == kind && entry.text == text);
        let entry = if let Some(at) = found {
            self.entries.remove(at)
        } else {
            self.make_room(kind);
            Entry {
                kind,
                text: text.to_owned(),
                title: String::new(),
                uses: Vec::new(),
                count: 0,
                worktrees: Vec::new(),
                projects: Vec::new(),
            }
        };
        self.entries.push(entry);
        let last = self.entries.len() - 1;
        let entry = &mut self.entries[last];
        entry.count = entry.count.saturating_add(1);
        entry.uses.push(used);
        if entry.uses.len() > SAMPLED {
            entry.uses.remove(0);
        }
        latest_first(&mut entry.worktrees, place.worktree.as_ref());
        latest_first(&mut entry.projects, place.project.as_ref());
        entry
    }

    /// Lets the least frecent entry of `kind` go when there are as many as are kept.
    fn make_room(&mut self, kind: Kind) {
        let kept = if kind == Kind::Page {
            KEPT_PAGES
        } else {
            KEPT_WORDS
        };
        if self.of(kind).count() < kept {
            return;
        }
        let now = now();
        let least = (self.entries.iter().enumerate())
            .filter(|(_, entry)| entry.kind == kind)
            .map(|(at, entry)| (at, rank::strength(entry, now)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(at, _)| at);
        if let Some(at) = least {
            let gone = self.entries.remove(at);
            self.learned
                .retain(|learned| !(learned.kind == kind && learned.text == gone.text));
        }
    }

    /// Learns that `input` led to the entry of `kind` with `text`, at `at`.
    fn learn(&mut self, kind: Kind, input: String, text: &str, at: i64) {
        let known = (self.learned.iter_mut())
            .find(|learned| learned.kind == kind && learned.input == input && learned.text == text);
        if let Some(learned) = known {
            learned.uses = rank::faded(learned, at) * 0.9 + 1.;
            learned.at = at;
            return;
        }
        if self.learned.len() >= KEPT_LEARNED
            && let Some(least) = (self.learned.iter().enumerate())
                .min_by(|a, b| rank::faded(a.1, at).total_cmp(&rank::faded(b.1, at)))
                .map(|(at, _)| at)
        {
            self.learned.swap_remove(least);
        }
        self.learned.push(Learned {
            kind,
            input,
            text: text.to_owned(),
            uses: 1.,
            at,
        });
    }
}

/// Puts `place`, if there's one, first in `list`, keeping at most [`PLACES`].
fn latest_first<T: Clone + PartialEq>(list: &mut Vec<T>, place: Option<&T>) {
    let Some(place) = place else {
        return;
    };
    list.retain(|kept| kept != place);
    list.insert(0, place.clone());
    list.truncate(PLACES);
}
