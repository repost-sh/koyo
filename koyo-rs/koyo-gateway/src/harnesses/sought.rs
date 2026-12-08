//! The watch on where the harnesses may be and what their installers run (`notify`), so a
//! harness installed, updated in place or removed, and a program an installer needs come or
//! gone, is seen at once: the folder of each place a harness is looked for, of each program an
//! installer needs on each folder of the login `PATH`, and of each file a harness found leads
//! to, each alone, or, where it isn't there yet, the nearest folder that is. Only a change to
//! one of those paths, or to a folder on the way to one, nudges; a read nudges nothing. It's
//! armed again after each look, as folders and links come and go.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::Sender;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use parking_lot::Mutex;

pub struct Sought {
    watcher: RecommendedWatcher,
    armed: BTreeSet<PathBuf>,
    /// The paths a change to, or on the way to, counts.
    wanted: Arc<Mutex<BTreeSet<PathBuf>>>,
}

impl Sought {
    /// A watch that sends `nudges` a nudge for each change that counts; armed by
    /// [`Sought::arm`].
    pub fn new(nudges: Sender<()>) -> notify::Result<Sought> {
        let wanted = Arc::new(Mutex::new(BTreeSet::<PathBuf>::new()));
        let looking = Arc::clone(&wanted);
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let counts = match &event {
                Ok(event) => {
                    !matches!(event.kind, EventKind::Access(_))
                        && (event.paths.iter()).any(|path| {
                            (looking.lock().iter())
                                .any(|wanted| wanted == path || wanted.starts_with(path))
                        })
                }
                Err(_) => true,
            };
            if counts {
                let _ = nudges.send(());
            }
        })?;
        Ok(Sought {
            watcher,
            armed: BTreeSet::new(),
            wanted,
        })
    }

    /// Watches `paths` as they are now.
    pub fn arm(&mut self, paths: BTreeSet<PathBuf>) {
        let watches: BTreeSet<PathBuf> = (paths.iter())
            .filter_map(|path| nearest_folder(path))
            .collect();
        *self.wanted.lock() = paths;
        self.armed.retain(|dir| {
            let keep = watches.contains(dir);
            if !keep {
                let _ = self.watcher.unwatch(dir);
            }
            keep
        });
        for dir in watches {
            if self.armed.contains(&dir) {
                continue;
            }
            match self.watcher.watch(&dir, RecursiveMode::NonRecursive) {
                Ok(()) => {
                    self.armed.insert(dir);
                }
                Err(error) => log::debug!("couldn't watch {} for the harnesses: {error}", dir.display()),
            }
        }
    }
}

/// The folder `path` is in, or on the way to it the nearest that's there.
fn nearest_folder(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .find(|dir| dir.is_dir())
        .map(Path::to_owned)
}
