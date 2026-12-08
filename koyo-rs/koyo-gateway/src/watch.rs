//! A watch on some paths (`notify`): the harnesses' files (`harnesses::list`), where the
//! harnesses may be and what their installers run (`harnesses::versions`), and the machine's own
//! Claude login (`accounts`). Each path is watched alone, by its own path,
//! where it's there and not a link; a folder whose every file counts, whole; a path that isn't
//! there yet, or a link, by the nearest folder on the way to it that's there, alone, so the path
//! made there, or the link changed, is seen. notify watches no path that isn't there: its macOS
//! backend refuses one (`append_path`), though `FSEvents` itself would watch it; and it follows a
//! link to what it leads to, which the watch's user names too where it counts.
//!
//! Only a change to a path, to one under a folder watched whole, or to a folder on the way to a
//! path, counts; a read counts nothing. What counts is sent the paths changed; a change the
//! system couldn't say, as when it dropped events, is sent as unknown. A path whose watch went
//! with what it watched, removed or replaced, as a write through a new file and a rename
//! replaces it on Linux, is watched again as the watch is next armed, which its user does after
//! each look, as files, folders and links come and go.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use parking_lot::Mutex;

/// How long the paths must be quiet before what changed is read, so an editor's or a harness's
/// burst of writes is read once.
const SETTLE: Duration = Duration::from_millis(50);
/// The longest a burst is let settle before what changed is read anyway.
const MOST_SETTLE: Duration = Duration::from_millis(500);

/// What a watch saw change.
pub enum Changed {
    /// These paths.
    At(Vec<PathBuf>),
    /// Something the system couldn't say.
    Unknown,
}

/// What changed in a burst of changes.
#[derive(Default)]
pub struct Burst {
    pub paths: BTreeSet<PathBuf>,
    /// Whether some of it couldn't be said.
    pub unknown: bool,
}

impl Burst {
    fn take(&mut self, changed: Changed) {
        match changed {
            Changed::At(paths) => self.paths.extend(paths),
            Changed::Unknown => self.unknown = true,
        }
    }
}

/// What a change is looked at against, and the watches it ended.
#[derive(Default)]
struct Shared {
    /// The paths: a change to one, or on the way to one, counts.
    paths: Vec<PathBuf>,
    /// The folders watched whole: a change under one counts.
    whole: Vec<PathBuf>,
    /// What's watched now.
    armed: BTreeSet<PathBuf>,
    /// What's watched now whose watch went with it, to be watched again.
    stale: BTreeSet<PathBuf>,
}

impl Shared {
    fn counts(&self, path: &Path) -> bool {
        self.whole.iter().any(|dir| path.starts_with(dir))
            || (self.paths.iter()).any(|wanted| wanted.starts_with(path))
    }

    /// Takes in `event`: whether it counts.
    fn saw(&mut self, event: &Event) -> bool {
        if matches!(event.kind, EventKind::Access(_)) {
            return false;
        }
        let gone = matches!(
            event.kind,
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
        );
        if gone {
            let ended = event.paths.iter().filter(|path| self.armed.contains(*path));
            let ended: Vec<PathBuf> = ended.cloned().collect();
            self.stale.extend(ended);
        }
        event.paths.iter().any(|path| self.counts(path))
    }
}

pub struct Watch {
    watcher: RecommendedWatcher,
    armed: BTreeMap<PathBuf, RecursiveMode>,
    shared: Arc<Mutex<Shared>>,
}

impl Watch {
    /// A watch that sends `changes` what changed of what counts; armed by [`Watch::arm`].
    pub fn new(changes: Sender<Changed>) -> notify::Result<Watch> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let looking = Arc::clone(&shared);
        let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let said = match event {
                Ok(event) if event.need_rescan() => Some(Changed::Unknown),
                Ok(event) => looking.lock().saw(&event).then_some(Changed::At(event.paths)),
                Err(_) => Some(Changed::Unknown),
            };
            if let Some(said) = said {
                let _ = changes.send(said);
            }
        })?;
        Ok(Watch {
            watcher,
            armed: BTreeMap::new(),
            shared,
        })
    }

    /// Watches `paths`, each alone, and `whole`, each folder with all under it, as they are
    /// now; a folder of `whole` that isn't there is watched as a path, till it is.
    pub fn arm(&mut self, paths: &BTreeSet<PathBuf>, whole: &BTreeSet<PathBuf>) {
        let mut watches: BTreeMap<PathBuf, RecursiveMode> = BTreeMap::new();
        let mut shared = Shared::default();
        for dir in whole.iter().map(|dir| canonical(dir)) {
            if dir.is_dir() {
                watches.insert(dir.clone(), RecursiveMode::Recursive);
                shared.whole.push(dir);
            } else {
                shared.paths.push(dir);
            }
        }
        shared.paths.extend(paths.iter().map(|path| canonical(path)));
        for path in &shared.paths {
            let linked = path.symlink_metadata().is_ok_and(|meta| meta.is_symlink());
            let there = (!linked && path.exists()).then_some(path.as_path());
            let at = there.or_else(|| path.ancestors().skip(1).find(|dir| dir.is_dir()));
            if let Some(at) = at {
                (watches.entry(at.to_owned())).or_insert(RecursiveMode::NonRecursive);
            }
        }
        let stale = std::mem::take(&mut self.shared.lock().stale);
        self.armed.retain(|path, mode| {
            let keep = watches.get(path) == Some(mode) && !stale.contains(path);
            if !keep {
                let _ = self.watcher.unwatch(path);
            }
            keep
        });
        for (path, mode) in watches {
            if self.armed.contains_key(&path) {
                continue;
            }
            match self.watcher.watch(&path, mode) {
                Ok(()) => {
                    self.armed.insert(path, mode);
                }
                Err(error) => log::warn!("couldn't watch {}: {error}", path.display()),
            }
        }
        shared.armed = self.armed.keys().cloned().collect();
        let mut now = self.shared.lock();
        shared.stale = std::mem::take(&mut now.stale);
        *now = shared;
    }
}

/// What changed in the burst `first` starts on `changes`, once they fall quiet for [`SETTLE`],
/// or [`MOST_SETTLE`] at most.
pub fn settle(first: Changed, changes: &Receiver<Changed>) -> Burst {
    let mut burst = Burst::default();
    burst.take(first);
    let start = Instant::now();
    while start.elapsed() < MOST_SETTLE {
        match changes.recv_timeout(SETTLE) {
            Ok(more) => burst.take(more),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    burst
}

/// `path` with its links resolved as far as it exists, the rest as written, so it reads as a
/// file system watch says the paths it reports.
pub fn canonical(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(resolved) = existing.canonicalize() {
            return rest.iter().rev().fold(resolved, |path, part| path.join(part));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return path.to_owned(),
        }
    }
}
