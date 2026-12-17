//! Linux's inotify, through `notify`, which watches each folder under the ones it's given by
//! itself, those made later as they're made. It reports from when a folder is watched on, and
//! keeps nothing of before: so each folder it begins to watch is reported as one it lost track of
//! until then, for whoever read it before to read it again whole. A checkout's first scan begins
//! after (`Watching::before_scan`), and covers that. Its moments are the count of its reports.
//!
//! A folder git ignores is watched too, as nothing here says which are: what's written in one is
//! dropped where it's reported, as on macOS.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use super::{Batch, Report, UNDATED, report};

/// The number of the next report.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// The platform's watcher, over every folder watched.
pub(crate) struct Platform {
    watcher: RecommendedWatcher,
    folders: Vec<PathBuf>,
}

impl Platform {
    /// What was written before a folder was watched is never reported.
    pub(crate) const TELLS_PAST: bool = false;

    /// The moment now: what's reported from here on has it, or a later one.
    pub(crate) fn now() -> u64 {
        NEXT.load(Ordering::Acquire)
    }

    pub(crate) fn start(folders: Vec<PathBuf>, since: u64) -> Result<Platform, String> {
        let config = Config::default().with_follow_symlinks(false);
        let watcher = RecommendedWatcher::new(heard, config).map_err(|error| refused(&error))?;
        let mut platform = Platform {
            watcher,
            folders: Vec::new(),
        };
        platform.cover(folders, since)?;
        Ok(platform)
    }

    pub(crate) fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Watches `folders`: the ones not among them any more are let go first, as one may hold or
    /// be in one that comes, and each that comes is reported lost once it's watched, as nothing
    /// tells what was written there since the moment `_since`. One watched already is watched on.
    pub(crate) fn cover(&mut self, folders: Vec<PathBuf>, _since: u64) -> Result<(), String> {
        let (kept, gone): (Vec<_>, Vec<_>) =
            (std::mem::take(&mut self.folders).into_iter()).partition(|was| folders.contains(was));
        self.folders = kept;
        for folder in gone {
            if let Err(error) = self.watcher.unwatch(&folder) {
                log::debug!("couldn't stop watching {}: {error}", folder.display());
            }
        }
        for folder in folders {
            if self.folders.contains(&folder) {
                continue;
            }
            (self.watcher.watch(&folder, RecursiveMode::Recursive))
                .map_err(|error| refused(&error))?;
            lost(&folder.to_string_lossy(), next());
            self.folders.push(folder);
        }
        Ok(())
    }
}

/// Why Linux watches nothing.
fn refused(error: &notify::Error) -> String {
    format!("Linux couldn't watch the checkout: {error}")
}

/// Takes one event from inotify, on its thread: a read changes nothing, and one that says events
/// were lost, or that couldn't be read, is of anywhere.
fn heard(event: notify::Result<Event>) {
    let event = match event {
        Ok(event) if event.need_rescan() => return lost("", UNDATED),
        Ok(event) => event,
        Err(error) => {
            log::warn!("what changed in a checkout couldn't be told: {error}");
            return lost("", UNDATED);
        }
    };
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    let mut batch = Batch::default();
    for path in &event.paths {
        batch.push(Report {
            path: &path.to_string_lossy(),
            lost: false,
            at: next(),
        });
    }
    report(batch);
}

/// The number of a report handed over now.
fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::AcqRel)
}

/// Reports that what changed at `path` and under it until `at` isn't known.
fn lost(path: &str, at: u64) {
    let mut batch = Batch::default();
    batch.push(Report {
        path,
        lost: true,
        at,
    });
    report(batch);
}
