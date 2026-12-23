//! Watching a project's git folders, for what follows its worktrees. macOS starts and stops a watch
//! through `fseventsd`, which takes seconds to answer on a busy machine (`koyo-project`'s watcher
//! has it measured), and a watch's folders are fixed: one more, or one less, is another watch. So
//! the watching has a thread of its own, which is told the folders and which nothing waits for. What
//! was written while a watch started may go unsaid, so once it watches, it wakes the follow to look
//! again.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use koyo_git::{Place, Repo};
use koyo_workspace_control::{Code, Failure};
use notify::{EventKind, RecursiveMode, Watcher};

use super::Wake;
use crate::wire;

/// What hears each change a watcher reports.
pub(super) type Heard = Box<dyn FnMut(notify::Result<notify::Event>) + Send>;

/// How long starting a watch may take before the log says so.
const SLOW: Duration = Duration::from_secs(1);

/// A project's git folders watched, until this is dropped.
pub(super) struct Watching {
    folders: Sender<Vec<PathBuf>>,
}

impl Watching {
    /// Watches `project`'s git folders with the watcher `make` makes, from as soon as it can, waking
    /// `wake` on each change there, and saying whether it was to the repository's `config`, in the
    /// first of them; a change the watcher couldn't say may have been. Reads only, which listing
    /// does itself, change nothing and wake nothing. The folders are this machine's, which its
    /// watcher follows: a container's repository has a watcher of its own there.
    pub(super) fn start<W: Watcher + Send + 'static>(
        project: &Path,
        wake: Sender<Wake>,
        make: impl FnOnce(Heard) -> notify::Result<W>,
    ) -> Result<Watching, Failure> {
        let unfollowed = |error: String| {
            let failure = format!("Couldn't follow {}: {error}", project.display());
            Failure::new(Code::Internal, failure)
        };
        let dirs = folders(project)?;
        let config = dirs.first().map(|common| common.join("config"));
        let changed = wake.clone();
        let heard = move |event: notify::Result<notify::Event>| {
            let reading = matches!(&event, Ok(event) if matches!(event.kind, EventKind::Access(_)));
            if !reading {
                let config = event.map_or(true, |event| {
                    (event.paths.iter()).any(|path| Some(path) == config.as_ref())
                });
                let _ = changed.send(Wake::Changed { config });
            }
        };
        let watcher = make(Box::new(heard)).map_err(|error| unfollowed(error.to_string()))?;
        let (folders, told) = crossbeam_channel::unbounded();
        let _ = folders.send(dirs);
        let named = project.to_owned();
        std::thread::Builder::new()
            .name("workspace-watch".into())
            .spawn(move || watch(watcher, &named, &told, &wake))
            .map_err(|error| unfollowed(error.to_string()))?;
        Ok(Watching { folders })
    }

    /// Has `project`'s git folders watched as they are now: a new worktree's too, and no longer one
    /// removed.
    pub(super) fn rewatch(&self, project: &Path) {
        match folders(project) {
            Ok(dirs) => {
                let _ = self.folders.send(dirs);
            }
            Err(failure) => {
                log::warn!("couldn't find {}'s git folders: {failure}", project.display());
            }
        }
    }
}

fn folders(project: &Path) -> Result<Vec<PathBuf>, Failure> {
    (Repo::open(&Place::Here, project).and_then(|repo| repo.metadata_dirs())).map_err(wire::git)
}

/// Has `watcher` watch the folders last `told`, each time others are, and wakes `wake` once it
/// does, until nothing tells it any more.
fn watch(
    mut watcher: impl Watcher,
    project: &Path,
    told: &Receiver<Vec<PathBuf>>,
    wake: &Sender<Wake>,
) {
    let mut covered = Vec::new();
    while let Ok(dirs) = told.recv() {
        let dirs = told.try_iter().last().unwrap_or(dirs);
        if dirs == covered {
            continue;
        }
        let began = Instant::now();
        let now = cover(&mut watcher, &covered, dirs);
        let took = began.elapsed();
        if took > SLOW {
            log::warn!("it took {took:.1?} to start watching {}'s git folders", project.display());
        }
        if now != covered {
            covered = now;
            let _ = wake.send(Wake::Look);
        }
    }
}

/// Has `watcher`, which watches the folders `before`, watch `dirs` instead, in one start: those of
/// them it does.
fn cover(watcher: &mut impl Watcher, before: &[PathBuf], dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut paths = watcher.paths_mut();
    for gone in before.iter().filter(|dir| !dirs.contains(dir)) {
        let _ = paths.remove(gone);
    }
    let mut covered = Vec::with_capacity(dirs.len());
    for dir in dirs {
        if !before.contains(&dir)
            && let Err(error) = paths.add(&dir, RecursiveMode::NonRecursive)
        {
            log::warn!("couldn't watch {}: {error}", dir.display());
            continue;
        }
        covered.push(dir);
    }
    match paths.commit() {
        Ok(()) => covered,
        Err(error) => {
            log::warn!("couldn't start watching a project's git folders: {error}");
            Vec::new()
        }
    }
}
