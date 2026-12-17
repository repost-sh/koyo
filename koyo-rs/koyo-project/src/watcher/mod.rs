//! One watcher for the whole process, which every open checkout registers its folders with.
//! The platform is slow to start watching (macOS can take a second for each watcher), so
//! however many checkouts are open, one watcher covers them all; checkouts registering at
//! once are covered by one restart. One thread of the hub's own starts and stops it, told
//! that the folders registered changed: a checkout that opens or closes waits on nothing and
//! starts no thread of its own. Measured with a thread for each checkout instead, all
//! waiting their turn at the platform: 348 of them in one process of the app's tests, and
//! most of its 121 checkouts' own threads held up making theirs.
//!
//! The platform can report what changed since a moment past (every report has an id, and a
//! stream can start from one), so a checkout doesn't wait for the watcher: it's registered with
//! the moment it was, its first scan starts at once, and the watcher is started meanwhile from
//! that moment, so what's written while it starts is reported too.
//! Measured: `fseventsd` answering a stream's start in 1.7 to 1.9 s on a busy machine, which
//! every checkout's first listing used to wait for, and each one opened after it as well.
//! While it starts a stream it answers the process nothing else, the moment it's at included:
//! a checkout registering meanwhile takes the moment the hub asked for just before the start
//! (`Hub::moment`). Measured without that, in the app's tests: 224 checkouts in one process
//! waiting to be told the moment, their first listings not begun after 30 s.
//!
//! What the platform reports is copied off its thread at once and sorted on a thread of
//! the hub's own: the platform drops reports it can't hand over, and sorting them waits on
//! each checkout's listings, which its worker may be filing.
//!
//! On Linux the platform is inotify (`inotify`), which can't report what changed since a moment
//! past, and is quick to start: there a checkout's first scan waits until its folders are watched
//! (`Watching::before_scan`), and finds what was written until then.

#[cfg(target_os = "macos")]
mod fsevents;
#[cfg(target_os = "linux")]
mod inotify;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{
    Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard,
    RwLockWriteGuard,
};

#[cfg(target_os = "macos")]
use self::fsevents::Platform;
#[cfg(target_os = "linux")]
use self::inotify::Platform;
use crate::places::Places;
use crate::shared::{Counters, Shared};

/// The most reports kept waiting to be sorted. Past it, the platform's thread is outrunning
/// the sorting, and they're thrown away for every checkout to be read again whole, as when
/// the platform loses track itself.
const MOST_WAITING: usize = 200_000;

/// The moment of a report of a lost track whose moment isn't known: it counts whenever it was.
const UNDATED: u64 = u64::MAX;

/// One thing the platform reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Report<'a> {
    /// Where: `""` when the platform didn't say.
    pub(crate) path: &'a str,
    /// The platform lost track of what changed under the path.
    pub(crate) lost: bool,
    /// The moment of it, as [`Platform::now`] tells them, or [`UNDATED`].
    pub(crate) at: u64,
}

/// Reports as the platform handed them over.
#[derive(Default)]
pub(crate) struct Batch {
    /// The paths one after another, so a batch is two allocations however many it holds.
    text: String,
    /// Where each path ends in `text`, whether the platform lost track there, and when.
    reports: Vec<(usize, bool, u64)>,
}

impl Batch {
    pub(crate) fn push(&mut self, report: Report) {
        self.text.push_str(report.path);
        self.reports.push((self.text.len(), report.lost, report.at));
    }

    fn iter(&self) -> impl Iterator<Item = Report<'_>> {
        let starts = std::iter::once(0).chain(self.reports.iter().map(|(end, ..)| *end));
        (starts.zip(&self.reports)).map(|(start, &(end, lost, at))| Report {
            path: &self.text[start..end],
            lost,
            at,
        })
    }
}

/// One checkout's folders, and where what's reported about them goes.
struct Target {
    places: Places,
    shared: Arc<Shared>,
    /// The moment what's reported is the checkout's from. Where the platform tells what's past,
    /// its moment when the checkout was registered, or one a little before it (`Hub::moment`);
    /// elsewhere the moment its first scan began, and [`UNDATED`] until then, as that scan finds
    /// what was written before it.
    since: AtomicU64,
    /// Whether the platform was asked to watch it, and does or can't.
    asked: Mutex<bool>,
    answered: Condvar,
}

struct Hub {
    targets: RwLock<Vec<Arc<Target>>>,
    /// Whether the folders registered changed since the platform last covered them.
    changed: Mutex<bool>,
    registered: Condvar,
    /// Why nothing is watched, when the thread that starts the platform couldn't start.
    unwatched: Option<String>,
    /// While the platform starts a watcher, the moment it was at just before; else 0.
    starting: AtomicU64,
    waiting: Mutex<Waiting>,
    arrived: Condvar,
}

/// Reports handed over and not sorted yet.
#[derive(Default)]
struct Waiting {
    batches: VecDeque<Batch>,
    reports: usize,
    /// More came than are kept: everything is to be read again.
    overflowed: bool,
}

static HUB: LazyLock<Hub> = LazyLock::new(|| {
    let started = std::thread::Builder::new()
        .name("project watcher".to_owned())
        .spawn(|| HUB.sort());
    if let Err(error) = started {
        log::error!("couldn't start sorting what the platform reports: {error}");
    }
    let covering = std::thread::Builder::new()
        .name("project watch".to_owned())
        .spawn(|| HUB.cover_as_registered());
    Hub {
        targets: RwLock::default(),
        changed: Mutex::default(),
        registered: Condvar::new(),
        unwatched: (covering.err())
            .map(|error| format!("couldn't start watching the checkout: {error}")),
        starting: AtomicU64::new(0),
        waiting: Mutex::default(),
        arrived: Condvar::new(),
    }
});

/// A checkout's folders, watched until this is dropped.
pub(crate) struct Watching {
    target: Arc<Target>,
}

/// Watches `places` for `shared`: whatever the platform reports about them from now on goes,
/// sorted, to the writes waiting for its worker. Returns at once, the platform starting from
/// the moment past it was called; when it can't watch, the checkout is told it's unwatched.
pub(crate) fn watch(shared: &Arc<Shared>, places: Places) -> Watching {
    let target = Arc::new(Target {
        places,
        shared: shared.clone(),
        since: AtomicU64::new(if Platform::TELLS_PAST { HUB.moment() } else { UNDATED }),
        asked: Mutex::default(),
        answered: Condvar::new(),
    });
    write(&HUB.targets).push(target.clone());
    match &HUB.unwatched {
        Some(why) => {
            shared.set_unwatched(why.clone());
            target.answer();
        }
        None => HUB.registered(),
    }
    Watching { target }
}

impl Watching {
    /// Called just before the checkout's first scan: where the platform can't tell what's past,
    /// waits until it watches the checkout, or said it can't, so whatever the scan is too early
    /// for is reported, and what's reported until now, the scan finds.
    pub(crate) fn before_scan(&self) {
        if Platform::TELLS_PAST {
            return;
        }
        let mut asked = lock(&self.target.asked);
        while !*asked {
            asked = (self.target.answered.wait(asked)).unwrap_or_else(PoisonError::into_inner);
        }
        drop(asked);
        self.target.since.store(HUB.moment(), Ordering::Release);
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        write(&HUB.targets).retain(|target| !Arc::ptr_eq(target, &self.target));
        HUB.registered();
    }
}

/// Takes `batch` off the platform's thread, to be sorted on the hub's.
pub(crate) fn report(batch: Batch) {
    let mut waiting = lock(&HUB.waiting);
    if waiting.overflowed {
        return;
    }
    waiting.reports += batch.reports.len();
    if waiting.reports > MOST_WAITING {
        *waiting = Waiting {
            overflowed: true,
            ..Waiting::default()
        };
    } else {
        waiting.batches.push_back(batch);
    }
    HUB.arrived.notify_one();
}

impl Hub {
    /// The platform's moment for a checkout registering now: what's reported from it on is
    /// the checkout's. While the platform starts a watcher it can't be asked, so the moment
    /// asked for just before stands in: an earlier one, from which what's reported is still
    /// all that's written from now on, and a little written before, read again for nothing.
    fn moment(&self) -> u64 {
        match self.starting.load(Ordering::Acquire) {
            0 => Platform::now(),
            before => before,
        }
    }

    /// The folders registered changed: the hub's thread has the platform cover them.
    fn registered(&self) {
        *lock(&self.changed) = true;
        self.registered.notify_one();
    }

    /// Has the platform cover the folders registered each time they change, for as long as
    /// the process runs. The platform's watcher is this thread's alone.
    fn cover_as_registered(&self) {
        let mut platform = None;
        loop {
            {
                let mut changed = lock(&self.changed);
                while !*changed {
                    let waited = self.registered.wait(changed);
                    changed = waited.unwrap_or_else(PoisonError::into_inner);
                }
                *changed = false;
            }
            self.cover(&mut platform);
        }
    }

    /// Has `platform` watch every folder registered, started again with them all unless it
    /// watches them already, and stopped once none is. Whoever registered while it started is
    /// covered by the next start, so checkouts opened together wait on one start, not one
    /// each. A checkout it can't watch is told so.
    fn cover(&self, platform: &mut Option<Platform>) {
        let targets: Vec<Arc<Target>> = read(&self.targets).clone();
        self.cover_all(&targets, platform);
        for target in targets {
            target.answer();
        }
    }

    /// Has `platform` watch every folder of `targets`, as [`Hub::cover`] does.
    fn cover_all(&self, targets: &[Arc<Target>], platform: &mut Option<Platform>) {
        let (folders, uncovered) = {
            let watched = platform.as_ref().map_or(&[][..], Platform::folders);
            let within = |folder: &PathBuf| watched.iter().any(|outer| folder.starts_with(outer));
            let uncovered: Vec<Arc<Target>> = (targets.iter())
                .filter(|target| !target.places.folders().all(|folder| within(&folder)))
                .cloned()
                .collect();
            let folders = outermost(targets.iter().flat_map(|t| t.places.folders()));
            (folders, uncovered)
        };
        if folders.is_empty() {
            *platform = None;
            return;
        }
        let Some(since) = (uncovered.iter().map(|target| target.since.load(Ordering::Acquire))).min() else {
            return;
        };
        self.starting.store(Platform::now(), Ordering::Release);
        let covered = match platform.as_mut() {
            Some(platform) => platform.cover(folders, since),
            None => Platform::start(folders, since).map(|started| *platform = Some(started)),
        };
        self.starting.store(0, Ordering::Release);
        if let Err(error) = covered {
            for target in uncovered {
                target.shared.set_unwatched(error.clone());
            }
        }
    }

    /// Sorts what the platform reports, for as long as the process runs.
    fn sort(&self) {
        loop {
            let waiting = {
                let mut waiting = lock(&self.waiting);
                while waiting.batches.is_empty() && !waiting.overflowed {
                    waiting = (self.arrived.wait(waiting)).unwrap_or_else(PoisonError::into_inner);
                }
                std::mem::take(&mut *waiting)
            };
            let mut batches = waiting.batches;
            if waiting.overflowed {
                let mut lost = Batch::default();
                lost.push(Report {
                    path: "",
                    lost: true,
                    at: UNDATED,
                });
                batches = VecDeque::from([lost]);
            }
            for target in read(&self.targets).iter() {
                target.take(&batches);
            }
        }
    }
}

impl Target {
    /// Notes that the platform watches it, or can't.
    fn answer(&self) {
        *lock(&self.asked) = true;
        self.answered.notify_all();
    }

    /// Sorts what's about this checkout in `batches`, from the moment it's the checkout's on
    /// (`since`), and puts what's worth taking up with what's waiting for its worker. Its listings are only looked at for a report about it.
    fn take(&self, batches: &VecDeque<Batch>) {
        let (mut heard, mut dropped, mut lost_track, mut seen) = (0, 0, 0, Vec::new());
        let mut tree = None;
        let since = self.since.load(Ordering::Acquire);
        for Report { path, lost, at } in batches.iter().flat_map(Batch::iter) {
            if at < since || !self.places.hears(path, lost) {
                continue;
            }
            heard += 1;
            let tree = tree.get_or_insert_with(|| self.shared.tree());
            let sorted = if lost {
                self.places.rescan(tree, path)
            } else {
                self.places.seen(tree, path)
            };
            match sorted {
                Some(sorted) => {
                    lost_track += u64::from(lost);
                    seen.push(sorted);
                }
                None => dropped += 1,
            }
        }
        drop(tree);
        if heard == 0 {
            return;
        }
        let counters = &self.shared.counters;
        Counters::add(&counters.events, heard);
        Counters::add(&counters.dropped, dropped);
        Counters::add(&counters.lost, lost_track);
        self.shared.heard(seen);
    }
}

/// Each of `folders` once, and none inside another: the platform reports a path once for
/// each watched folder it's in.
fn outermost(folders: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = folders.collect();
    folders.sort_by_key(|folder| folder.as_os_str().len());
    let mut outermost: Vec<PathBuf> = Vec::new();
    for folder in folders {
        if !outermost.iter().any(|outer| folder.starts_with(outer)) {
            outermost.push(folder);
        }
    }
    outermost
}

/// Takes a lock whoever held it last: what's behind these is whole between statements.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::entry::{Entry, Kind};
    use crate::ignores::Ignores;
    use crate::tree::Dir;

    fn reported(path: &str, lost: bool, at: u64) -> Report<'_> {
        Report { path, lost, at }
    }

    #[test]
    fn what_was_written_before_is_not_heard_and_a_lost_track_is_lost_where_a_consumer_reads() {
        let shared = Arc::new(Shared::new("/work/app".into(), 10));
        let node_modules = Entry {
            name: "node_modules".into(),
            kind: Kind::Dir,
            ignored: true,
        };
        let root = Dir {
            entries: Arc::from([node_modules]),
            ignored: false,
            rules: Ignores::excludes(Path::new("/work/app"), &[]),
        };
        shared.tree_mut().put("".into(), root);
        let target = Target {
            places: Places::new(Path::new("/work/app"), None),
            shared: shared.clone(),
            since: AtomicU64::new(5),
            asked: Mutex::default(),
            answered: Condvar::new(),
        };
        let mut batch = Batch::default();
        batch.push(reported("/work/app/node_modules/react", true, UNDATED));
        batch.push(reported("/work/app", true, 4));
        batch.push(reported("/work/app/src/written-before.rs", false, 4));
        batch.push(reported("/work/app/src/a.rs", false, 7));
        batch.push(reported("/work/app", true, UNDATED));
        target.take(&VecDeque::from([batch]));
        let stats = shared.stats();
        assert_eq!((stats.events, stats.dropped, stats.lost), (3, 1, 1));
    }

    #[test]
    fn folders_inside_others_are_watched_through_them() {
        let folders = ["/a/b/.git", "/a/b", "/c", "/a/bc", "/c"].map(PathBuf::from);
        assert_eq!(
            outermost(folders.into_iter()),
            ["/c", "/a/b", "/a/bc"].map(PathBuf::from)
        );
    }

    #[test]
    fn a_batch_gives_back_its_paths_in_order() {
        let mut batch = Batch::default();
        let reports = [("/a/b", false, 1), ("", true, 2), ("/c", false, 3)]
            .map(|(path, lost, at)| reported(path, lost, at));
        for report in reports {
            batch.push(report);
        }
        assert!(batch.iter().eq(reports));
    }
}
