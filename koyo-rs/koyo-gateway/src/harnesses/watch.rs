//! The watch on the list (`list`), as the workspace service watches a repository's git folders
//! (`notify`): each listed folder that's there, whole; the folder of each listed file, and of
//! each listed folder that isn't there yet, the nearest that is, alone, so a file or a folder
//! made there is seen; and what the links on the list lead to, a folder whole, the folder of a
//! file alone. Only a change to a listed path, to one under a listed folder or a link's
//! folder, or to a folder on the way to a listed path, nudges; a read nudges nothing. The
//! watch is armed again after each scan, as folders come and go.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::Sender;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use parking_lot::Mutex;

use super::list::{Home, canonical};

/// What a change is looked at against.
#[derive(Default)]
struct Wanted {
    /// The paths on the list: a change to one, under one, or on the way to one counts.
    listed: Vec<PathBuf>,
    /// The folders watched whole: a change under one counts.
    whole: Vec<PathBuf>,
}

impl Wanted {
    fn counts(&self, path: &Path) -> bool {
        self.whole.iter().any(|dir| path.starts_with(dir))
            || (self.listed.iter())
                .any(|listed| path.starts_with(listed) || listed.starts_with(path))
    }
}

pub struct Watch {
    watcher: RecommendedWatcher,
    armed: BTreeMap<PathBuf, RecursiveMode>,
    wanted: Arc<Mutex<Wanted>>,
}

impl Watch {
    /// A watch that sends `nudges` a nudge for each change that counts; armed by
    /// [`Watch::arm`].
    pub fn new(nudges: Sender<()>) -> notify::Result<Watch> {
        let wanted = Arc::new(Mutex::new(Wanted::default()));
        let looking = Arc::clone(&wanted);
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let counts = match &event {
                Ok(event) => {
                    !matches!(event.kind, EventKind::Access(_))
                        && (event.paths.iter()).any(|path| looking.lock().counts(path))
                }
                Err(_) => true,
            };
            if counts {
                let _ = nudges.send(());
            }
        })?;
        Ok(Watch {
            watcher,
            armed: BTreeMap::new(),
            wanted,
        })
    }

    /// Watches the list in `home` as it is now, and `led_to`, what its links lead to.
    pub fn arm(&mut self, home: &Home, led_to: &BTreeMap<PathBuf, RecursiveMode>) {
        let mut wanted = Wanted::default();
        let mut watches = led_to.clone();
        for (dir, mode) in led_to {
            if *mode == RecursiveMode::Recursive {
                wanted.whole.push(dir.clone());
            }
        }
        let listed = home.list.entries().map(|entry| (entry.path, entry.folder.is_some()));
        for (path, folder) in listed.chain([(home.global_config(), false)]) {
            let path = canonical(&path);
            if folder && path.is_dir() {
                watches.insert(path.clone(), RecursiveMode::Recursive);
                wanted.whole.push(path.clone());
            } else if let Some(there) = path.ancestors().skip(1).find(|dir| dir.is_dir()) {
                watches
                    .entry(there.to_owned())
                    .or_insert(RecursiveMode::NonRecursive);
            }
            wanted.listed.push(path);
        }
        *self.wanted.lock() = wanted;
        self.armed.retain(|dir, mode| {
            let keep = watches.get(dir) == Some(mode);
            if !keep {
                let _ = self.watcher.unwatch(dir);
            }
            keep
        });
        for (dir, mode) in watches {
            if self.armed.contains_key(&dir) {
                continue;
            }
            match self.watcher.watch(&dir, mode) {
                Ok(()) => {
                    self.armed.insert(dir, mode);
                }
                Err(error) => log::warn!("couldn't watch {}: {error}", dir.display()),
            }
        }
    }
}
