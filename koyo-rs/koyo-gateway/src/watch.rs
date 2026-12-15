//! A watch on some paths (`notify`): the harnesses' files (`harnesses::list`), where the
//! harnesses may be and what their installers run (`harnesses::versions`), and the usage the
//! agent host's chats heard (`readings`). Each path is watched alone, by its own path,
//! where it's there and not a link; a folder whose every file counts, whole; a path that isn't
//! there yet, or a link, by the nearest folder on the way to it that's there, alone, so the path
//! made there, or the link changed, is seen; and what a link leads to too, alone or whole as the
//! link is, so a change through it is. notify watches no path that isn't there: its macOS backend
//! refuses one (`append_path`), though `FSEvents` itself would watch it; and it follows a link to
//! what it leads to, so a link is never watched by its own path.
//!
//! Only a change to a path, to one under a folder watched whole, or to a folder on the way to a
//! path, counts; a read counts nothing. What counts is sent the paths changed, as the system says
//! them, a watched path at itself or at what it leads to ([`reported_at`]); a change the system
//! couldn't say, as when it dropped events, is sent as unknown. A path whose watch went with what
//! it watched, removed or replaced, as a write through a new file and a rename replaces it on
//! Linux, is watched again as the watch is next armed, which its user does after each look, as
//! files, folders and links come and go. An arm that changes what's watched restarts the system's
//! watch, which says nothing of a change made meanwhile, so it sends unknown: its user reads again
//! what it watches, and arms it as it is then, which changes nothing more.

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
    paths: BTreeSet<PathBuf>,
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
    /// Where what changed is sent.
    changes: Sender<Changed>,
}

impl Watch {
    /// A watch that sends `changes` what changed of what counts; armed by [`Watch::arm`].
    pub fn new(changes: Sender<Changed>) -> notify::Result<Watch> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let looking = Arc::clone(&shared);
        let telling = changes.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let said = match event {
                Ok(event) if event.need_rescan() => Some(Changed::Unknown),
                Ok(event) => looking.lock().saw(&event).then_some(Changed::At(event.paths)),
                Err(_) => Some(Changed::Unknown),
            };
            if let Some(said) = said {
                let _ = telling.send(said);
            }
        })?;
        Ok(Watch {
            watcher,
            armed: BTreeMap::new(),
            shared,
            changes,
        })
    }

    /// Watches `paths`, each alone, and `whole`, each folder with all under it, as they are now,
    /// a link as itself and as what it leads to ([`reported_at`]); a folder of `whole` that isn't
    /// there is watched as a path, till it is. When that changes what's watched, a change made
    /// meanwhile may go unsaid, so it sends [`Changed::Unknown`].
    pub fn arm(&mut self, paths: &BTreeSet<PathBuf>, whole: &BTreeSet<PathBuf>) {
        let mut watches: BTreeMap<PathBuf, RecursiveMode> = BTreeMap::new();
        let mut shared = Shared::default();
        for [itself, dir] in whole.iter().map(|dir| reported_at(dir)) {
            shared.paths.insert(itself);
            if dir.is_dir() {
                watches.insert(dir.clone(), RecursiveMode::Recursive);
                shared.whole.push(dir);
            } else {
                shared.paths.insert(dir);
            }
        }
        shared.paths.extend(paths.iter().flat_map(|path| reported_at(path)));
        for path in &shared.paths {
            let linked = path.symlink_metadata().is_ok_and(|meta| meta.is_symlink());
            let there = (!linked && path.exists()).then_some(path.as_path());
            let at = there.or_else(|| path.ancestors().skip(1).find(|dir| dir.is_dir()));
            if let Some(at) = at {
                (watches.entry(at.to_owned())).or_insert(RecursiveMode::NonRecursive);
            }
        }
        let stale = std::mem::take(&mut self.shared.lock().stale);
        let mut rearmed = false;
        self.armed.retain(|path, mode| {
            let keep = watches.get(path) == Some(mode) && !stale.contains(path);
            if !keep {
                rearmed = true;
                let _ = self.watcher.unwatch(path);
            }
            keep
        });
        for (path, mode) in watches {
            if self.armed.contains_key(&path) {
                continue;
            }
            rearmed = true;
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
        drop(now);
        if rearmed {
            let _ = self.changes.send(Changed::Unknown);
        }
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

/// Where a file system watch says a change of `path` is: at `path` itself, a link as the link
/// ([`itself`]), and at what it leads to ([`canonical`]); the one place twice where it's no link.
pub fn reported_at(path: &Path) -> [PathBuf; 2] {
    [itself(path), canonical(path)]
}

/// `path` itself, a link as the link: the folders on the way to it with their links resolved
/// ([`canonical`]), its own name as written, so it reads as a file system watch says a change to
/// it.
fn itself(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => canonical(parent).join(name),
        _ => canonical(path),
    }
}

/// `path` with its links resolved as far as it exists, the rest as written: what it leads to, so
/// it reads as a file system watch says a change there.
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn an_arm_that_changes_whats_watched_says_a_change_may_have_gone_unsaid() {
        let dir = Path::new(env!("KOYO_TARGET_DIR"))
            .join("test-watch")
            .join(format!("rearm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (one, two) = (dir.join("one"), dir.join("two"));
        fs::write(&one, "1").unwrap();
        fs::write(&two, "2").unwrap();
        let (changes, seen) = crossbeam_channel::unbounded();
        let mut watch = Watch::new(changes).unwrap();
        let unknown = |seen: &Receiver<Changed>| matches!(seen.try_recv(), Ok(Changed::Unknown));

        watch.arm(&BTreeSet::from([one.clone()]), &BTreeSet::new());
        assert!(unknown(&seen), "the first arm watched what nothing did");
        watch.arm(&BTreeSet::from([one.clone()]), &BTreeSet::new());
        assert!(seen.try_recv().is_err(), "an arm that changed nothing said something");
        watch.arm(&BTreeSet::from([one, two]), &BTreeSet::new());
        assert!(unknown(&seen), "an arm that watched more said nothing");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_link_moved_to_another_target_counts() {
        let dir = Path::new(env!("KOYO_TARGET_DIR"))
            .join("test-watch")
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("versions")).unwrap();
        for version in ["1", "2"] {
            fs::write(dir.join("versions").join(version), version).unwrap();
        }
        let link = dir.join("bin/claude");
        symlink(dir.join("versions/1"), &link).unwrap();
        let (changes, seen) = crossbeam_channel::unbounded();
        let mut watch = Watch::new(changes).unwrap();
        watch.arm(&BTreeSet::from([link.clone()]), &BTreeSet::new());

        let moving = dir.join("bin/claude.moving");
        symlink(dir.join("versions/2"), &moving).unwrap();
        fs::rename(&moving, &link).unwrap();
        let link = itself(&link);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let said = seen.recv_deadline(deadline).expect("the moved link didn't count");
            if matches!(said, Changed::At(paths) if paths.contains(&link)) {
                break;
            }
        }
    }
}
