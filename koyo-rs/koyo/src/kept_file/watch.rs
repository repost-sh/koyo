//! Single-file macOS kqueue watcher shared by settings and passive account usage caches.
//! Watches the open file descriptor (surviving atomic renames via dev/ino verification), falls
//! back to watching the parent folder while the file is absent, settles rapid saves, and backs
//! off exponentially if the watch fails.

use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

use kqueue::{EventData, EventFilter, FilterFlag, Watcher};

use crate::blocking::Blocking;

/// How long a file that changed must be still before it's looked at: a save is several writes.
const SETTLE: Duration = Duration::from_millis(100);
/// Backoff bounds after a watch error.
const AGAIN_FIRST: Duration = Duration::from_secs(1);
const AGAIN_LAST: Duration = Duration::from_secs(60);
/// Retries when another file is renamed over `path` while setting up the vnode watch.
const TRIES: usize = 3;

/// When `path` was last modified on disk, or `None` if unreadable.
pub fn modified(path: &Path, _: Blocking<'_>) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|meta| meta.modified().ok())
}

/// Watches `path`, invoking `on_change(modified, may)` whenever `modified` advances past `seen`,
/// until `on_change` returns `false`.
pub fn watch(
    path: &Path,
    seen: Option<SystemTime>,
    may: Blocking<'_>,
    on_change: impl FnMut(Option<SystemTime>, Blocking<'_>) -> bool,
) {
    watch_opening(path, seen, may, on_change, |path| File::open(path));
}

/// [`watch`], opening `path` through `open` (test seam for rename races).
pub fn watch_opening(
    path: &Path,
    mut seen: Option<SystemTime>,
    may: Blocking<'_>,
    mut on_change: impl FnMut(Option<SystemTime>, Blocking<'_>) -> bool,
    mut open: impl FnMut(&Path) -> io::Result<File>,
) {
    let (_never, wait) = std::sync::mpsc::channel::<()>();
    let mut again = AGAIN_FIRST;
    loop {
        let Err(error) = follow(path, &mut seen, may, &mut on_change, &mut open) else {
            return;
        };
        log::warn!(
            "the watch on {} failed, and is set again in {} s: {error}",
            path.display(),
            again.as_secs()
        );
        let _ = wait.recv_timeout(again);
        again = (again * 2).min(AGAIN_LAST);
    }
}

fn follow(
    path: &Path,
    seen: &mut Option<SystemTime>,
    may: Blocking<'_>,
    on_change: &mut impl FnMut(Option<SystemTime>, Blocking<'_>) -> bool,
    open: &mut impl FnMut(&Path) -> io::Result<File>,
) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(folder)?;
    let mut watcher = Watcher::new()?;
    let mut held = None;
    loop {
        let unopened = rewatch(&mut watcher, &mut held, path, folder, open, may)?;
        let current = modified(path, may);
        if unopened == Some(io::ErrorKind::NotFound) && current.is_some() {
            continue;
        }
        if current == *seen {
            stirs(&watcher, None)?;
        } else if !stirs(&watcher, Some(SETTLE))? {
            *seen = current;
            if !on_change(current, may) {
                return Ok(());
            }
        }
    }
}

fn rewatch(
    watcher: &mut Watcher,
    held: &mut Option<File>,
    path: &Path,
    folder: &Path,
    open: &mut impl FnMut(&Path) -> io::Result<File>,
    may: Blocking<'_>,
) -> io::Result<Option<io::ErrorKind>> {
    let changes = FilterFlag::NOTE_WRITE
        | FilterFlag::NOTE_EXTEND
        | FilterFlag::NOTE_ATTRIB
        | FilterFlag::NOTE_DELETE
        | FilterFlag::NOTE_RENAME;
    for _ in 0..TRIES {
        if let Some(file) = held.take() {
            let _ = watcher.remove_fd(file.as_raw_fd(), EventFilter::EVFILT_VNODE);
        }
        let _ = watcher.remove_filename(folder, EventFilter::EVFILT_VNODE);
        let file = match open(path) {
            Ok(file) => file,
            Err(error) => {
                watcher.add_filename(folder, EventFilter::EVFILT_VNODE, FilterFlag::NOTE_WRITE)?;
                watcher.watch()?;
                return Ok(Some(error.kind()));
            }
        };
        watcher.add_fd(file.as_raw_fd(), EventFilter::EVFILT_VNODE, changes)?;
        watcher.watch()?;
        let named = names(path, &file, may);
        *held = Some(file);
        if named {
            return Ok(None);
        }
    }
    Err(io::Error::other(
        "another file was renamed over it each time it was watched",
    ))
}

fn names(path: &Path, file: &File, _: Blocking<'_>) -> bool {
    match (fs::metadata(path), file.metadata()) {
        (Ok(named), Ok(open)) => (named.dev(), named.ino()) == (open.dev(), open.ino()),
        _ => false,
    }
}

fn stirs(watcher: &Watcher, wait: Option<Duration>) -> io::Result<bool> {
    while let Some(event) = watcher.poll_forever(wait) {
        match event.data {
            EventData::Error(error) if error.kind() == io::ErrorKind::Interrupted => {}
            EventData::Error(error) => return Err(error),
            _ => return Ok(true),
        }
    }
    Ok(false)
}
