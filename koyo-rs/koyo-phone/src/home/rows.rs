//! A worktree's sessions and rows on the home, as the Mac's sidebar lists the worktree's tabs.
//! Its sessions (`placed`): its chats a tab shows open, each in the worktree its folder is in, the
//! innermost, and its terminals, each in the one its host says; in the order of the Mac's tabs,
//! and of each tab's panes, that show them, those no tab shows after; with its sessions standing
//! alone, its chats then its terminals, as their hosts list them. A host's sessions in none of its
//! worktrees are its loose ones. Its rows: laid out by a Mac, a tab of several
//! pages or of a terminal group on one row, in the place of the first session it shows, and every
//! other session on a row of its own, in their order, a terminal alone in its tab with its move
//! back in the group; standing alone, each session on a row of its own.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use koyo_chat_api::activity::Activity;
use koyo_pool_api::DeviceId;

use super::{HomeRow, HomeSession, HomeTab, TabShape, ToGroup};
use crate::answered::Answered;
use crate::layouts::{LaidPage, LaidTab, MoveTo};
use crate::projects::Worktree;
use crate::update::{ListedTerminal, ListedThread};

/// A worktree's tabs as the Mac that lays it out lists them, as the home draws them: that Mac,
/// and its tabs.
pub type Laid<'a> = (DeviceId, &'a [TabShape]);

/// What a pane shows, or what a session is: a terminal by its handle, a chat by its thread's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Shows<'a> {
    Terminal(&'a str),
    Chat(&'a str),
}

impl HomeSession {
    /// What it is: a terminal by its handle, a chat by its thread's id.
    fn shows(&self) -> Shows<'_> {
        match self {
            HomeSession::Chat { thread, .. } => Shows::Chat(&thread.summary.id.0),
            HomeSession::Terminal { terminal, .. } => {
                Shows::Terminal(&terminal.summary.record.handle.0)
            }
        }
    }
}

impl LaidPage {
    /// The sessions it shows: its terminal by its handle, its chat by its thread's id, a chat in
    /// its provider's own CLI as both.
    fn shown(&self) -> impl Iterator<Item = Shows<'_>> {
        let terminal = self.terminal.as_deref().map(Shows::Terminal);
        terminal.into_iter().chain(self.chat.as_deref().map(Shows::Chat))
    }
}

/// Each host's sessions, each in the worktree of the home it's open in, with what goes on in the
/// chats of each no tab shows; and each host's sessions in none, its loose ones.
#[derive(Default)]
pub struct Placed<'a> {
    worktrees: HashMap<(DeviceId, &'a Path), (Vec<HomeSession>, Activity)>,
    loose: HashMap<DeviceId, Vec<HomeSession>>,
}

impl<'a> Placed<'a> {
    /// The sessions of `hosts`, of those each lists, `threads` and `terminals`, each put in the
    /// worktree of `worktrees` on its host it's open in: a chat a tab shows in the innermost whose
    /// folder holds its own, a terminal in the one its host says, each host's chats first; what
    /// goes on in a chat no tab shows told of its worktree's.
    pub fn of(
        hosts: &[DeviceId],
        worktrees: impl IntoIterator<Item = &'a Worktree>,
        threads: &'a Answered<Vec<Arc<ListedThread>>>,
        terminals: &'a Answered<Vec<Arc<ListedTerminal>>>,
    ) -> Placed<'a> {
        let mut placed = Placed::default();
        for worktree in worktrees {
            let at = (worktree.host, worktree.checkout.path.as_path());
            placed.worktrees.insert(at, (Vec::new(), Activity::default()));
        }
        for host in hosts {
            for thread in threads.get(host).into_iter().flatten() {
                let at = Path::new(&thread.summary.cwd)
                    .ancestors()
                    .map(|folder| (*host, folder));
                let held = at.into_iter().find(|at| placed.worktrees.contains_key(at));
                let session = || HomeSession::Chat {
                    host: *host,
                    thread: Arc::clone(thread),
                };
                match (held.and_then(|at| placed.worktrees.get_mut(&at)), thread.summary.tab_open) {
                    (Some((sessions, _)), true) => sessions.push(session()),
                    (Some((_, untold)), false) => *untold = *untold + thread.activity,
                    (None, true) => placed.loose.entry(*host).or_default().push(session()),
                    (None, false) => {}
                }
            }
            for terminal in terminals.get(host).into_iter().flatten() {
                let session = HomeSession::Terminal {
                    host: *host,
                    terminal: Arc::clone(terminal),
                };
                let place = terminal.summary.record.worktree.as_ref();
                let at = place
                    .and_then(|place| placed.worktrees.get_mut(&(*host, place.path.as_path())));
                match at {
                    Some((sessions, _)) => sessions.push(session),
                    None => placed.loose.entry(*host).or_default().push(session),
                }
            }
        }
        placed
    }

    /// The sessions open in `worktree`, its chats a tab shows then its terminals, and what goes on
    /// in its chats no tab shows.
    pub fn take(&mut self, worktree: &'a Worktree) -> (Vec<HomeSession>, Activity) {
        let at = (worktree.host, worktree.checkout.path.as_path());
        self.worktrees.remove(&at).unwrap_or_default()
    }

    /// `host`'s sessions in none of its worktrees.
    pub fn loose(&mut self, host: &DeviceId) -> Vec<HomeSession> {
        self.loose.remove(host).unwrap_or_default()
    }
}

/// `sessions`, arranged as the Mac's tabs `laid` lay them out, as rows: none, standing alone.
pub fn rows(sessions: Vec<HomeSession>, laid: Option<Laid<'_>>) -> Vec<HomeRow> {
    let Some((mac, tabs)) = laid else {
        let alone = |session| HomeRow::Session {
            session,
            to_group: None,
        };
        return sessions.into_iter().map(alone).collect();
    };
    let mut first: HashMap<Shows<'_>, (usize, usize, usize)> = HashMap::new();
    for (place, tab) in tabs.iter().enumerate() {
        for (at, page) in tab.pages.iter().enumerate() {
            for shows in page.shown() {
                let rank = first.len();
                first.entry(shows).or_insert((rank, place, at));
            }
        }
    }
    let first_of = |session: &HomeSession| first.get(&session.shows()).copied();
    let placed: Vec<(HomeSession, Option<(usize, usize)>)> =
        (in_order(sessions, |session| first_of(session).map(|(rank, ..)| rank)).into_iter())
            .map(|session| {
                let at = first_of(&session).map(|(_, place, at)| (place, at));
                (session, at)
            })
            .collect();
    let rowed: HashSet<usize> = (placed.iter())
        .filter_map(|(_, at)| at.map(|(place, _)| place))
        .filter(|place| is_a_row(&tabs[*place]))
        .collect();
    let mut rows: Vec<HomeRow> = Vec::new();
    let mut at_row: HashMap<usize, usize> = HashMap::new();
    for (session, at) in placed {
        let Some((place, at)) = at else {
            rows.push(HomeRow::Session {
                session,
                to_group: None,
            });
            continue;
        };
        if !rowed.contains(&place) {
            let to_group = to_group(&tabs[place].pages[at], mac);
            rows.push(HomeRow::Session { session, to_group });
            continue;
        }
        if let Some(HomeRow::Tab(tab)) = at_row.get(&place).and_then(|row| rows.get_mut(*row)) {
            tab.sessions.push(session);
            continue;
        }
        at_row.insert(place, rows.len());
        rows.push(HomeRow::Tab(tab_row((mac, tabs), place, session)));
    }
    rows
}

/// `items` with those `rank` ranks first, in its order, and the rest after, as they were.
pub fn in_order<T>(
    items: impl IntoIterator<Item = T>,
    rank: impl Fn(&T) -> Option<usize>,
) -> Vec<T> {
    let mut ranked: Vec<(Option<usize>, usize, T)> = (items.into_iter().enumerate())
        .map(|(was, item)| (rank(&item), was, item))
        .collect();
    ranked.sort_by_key(|(rank, was, _)| (rank.is_none(), *rank, *was));
    ranked.into_iter().map(|(_, _, item)| item).collect()
}

/// Whether `tab` is a row of its own: it has several pages, or one of a terminal group.
fn is_a_row(tab: &TabShape) -> bool {
    tab.pages.len() > 1 || tab.pages.iter().any(|page| page.group.is_some())
}

/// The row of the tab at `place` of the Mac's tabs `laid`, holding `first`, the first session it
/// shows.
fn tab_row((mac, tabs): Laid<'_>, place: usize, first: HomeSession) -> HomeTab {
    let tab = &tabs[place];
    let group = match tab.pages.as_slice() {
        [first, rest @ ..] if rest.iter().all(|page| page.group.is_some()) => first.group.clone(),
        _ => None,
    };
    HomeTab {
        mac,
        place,
        tabs: tabs.len(),
        tab: tab.clone(),
        sessions: vec![first],
        group,
    }
}

/// The move the row of a session `page` shows offers, a Mac's, `mac`: of a terminal in a pane of
/// its own, back in its worktree's terminal group; none for a page of anything else.
fn to_group(page: &LaidPage, mac: DeviceId) -> Option<ToGroup> {
    let terminal = page.terminal.clone().filter(|_| page.moves == Some(MoveTo::Group))?;
    Some(ToGroup {
        mac,
        pane: page.pane,
        terminal,
    })
}

/// `tab` as the home draws it: its tree, its pages and what each shows; what changes as a page is
/// used left out, the page the person at the Mac is in, the pages' titles, a page's address and a
/// viewer's file.
pub fn shape(tab: &LaidTab) -> TabShape {
    let page = |page: &LaidPage| LaidPage {
        title: String::new(),
        url: None,
        file: None,
        ..page.clone()
    };
    TabShape {
        layout: tab.layout.clone(),
        pages: tab.pages.iter().map(page).collect(),
    }
}
