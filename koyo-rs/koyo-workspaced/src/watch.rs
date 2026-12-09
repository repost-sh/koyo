//! `koyo workspace watch [--recursive <folder>]... [<folder>]...`, Koyo's watcher of a worktree's
//! git and of its checkout's `.koyo/`, which the workspace service runs in the worktree's
//! container (`docs/cloud.md` 3.2, 4.2, E9): it watches each folder it's given, one after
//! `--recursive` with all that's under it, any other alone, and prints a line for each, first each
//! folder it watches, as anything there may have changed before it watched, then each path that
//! changes, until what reads it stops reading. A folder that isn't there yet is watched from the
//! moment it's made, its parent watched alone meanwhile, and once it's made its own line says
//! anything in it may have changed; nothing else of the parent's is said. One made and gone again
//! before it's watched is watched when it's made again. A change the system couldn't say counts as
//! one to the first folder. It only reads, and a read counts nothing.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

/// The words after Koyo's program's own that run it.
pub const WATCH: &str = "watch";

/// Watches the folders `args` name, printing what changes, until standard output closes.
pub fn main(args: impl Iterator<Item = String>) -> Result<(), String> {
    let folders = folders(args)?;
    watch(&folders, io::stdout().lock())
}

/// The folders `args` name, each with how it's watched.
fn folders(mut args: impl Iterator<Item = String>) -> Result<Vec<(PathBuf, RecursiveMode)>, String> {
    let mut folders = Vec::new();
    while let Some(arg) = args.next() {
        let folder = match arg.as_str() {
            "--recursive" => {
                let folder = args.next().ok_or("--recursive needs a folder")?;
                (PathBuf::from(folder), RecursiveMode::Recursive)
            }
            _ => (PathBuf::from(arg), RecursiveMode::NonRecursive),
        };
        folders.push(folder);
    }
    if folders.is_empty() {
        return Err("usage: watch [--recursive <folder>]... [<folder>]...".to_owned());
    }
    Ok(folders)
}

/// A folder that wasn't there as the watch began: its parent is watched alone, and it's watched
/// while it's there.
struct Awaited {
    folder: PathBuf,
    mode: RecursiveMode,
    watched: bool,
}

impl Awaited {
    /// Watches the folder with `watcher` once it's made, unless it's watched; watched again once
    /// it's made again when it's gone.
    fn arm(&mut self, watcher: &mut RecommendedWatcher) -> Result<(), String> {
        if !self.folder.is_dir() {
            self.watched = false;
            return Ok(());
        }
        if self.watched {
            return Ok(());
        }
        match watcher.watch(&self.folder, self.mode) {
            Ok(()) => self.watched = true,
            Err(error) if self.folder.is_dir() => {
                return Err(format!("couldn't watch {}: {error}", self.folder.display()));
            }
            Err(_) => {}
        }
        Ok(())
    }
}

/// Watches `folders`, printing to `out` a line for each, then one for each path under one of
/// them that changes, until `out` can't be written.
fn watch(folders: &[(PathBuf, RecursiveMode)], mut out: impl Write) -> Result<(), String> {
    let (paths, seen) = crossbeam_channel::unbounded();
    let first = folders.first().map(|(folder, _)| folder.clone()).unwrap_or_default();
    let mut watcher: RecommendedWatcher =
        notify::recommended_watcher(move |event: notify::Result<Event>| match event {
            Ok(event) if matches!(event.kind, EventKind::Access(_)) => {}
            Ok(event) => {
                for path in event.paths {
                    let _ = paths.send(path);
                }
            }
            Err(_) => {
                let _ = paths.send(first.clone());
            }
        })
        .map_err(|error| format!("couldn't watch: {error}"))?;
    let mut awaited = Vec::new();
    for (folder, mode) in folders {
        if !folder.is_dir() {
            let parent = folder.parent().unwrap_or(folder);
            (watcher.watch(parent, RecursiveMode::NonRecursive))
                .map_err(|error| format!("couldn't watch {}: {error}", parent.display()))?;
            awaited.push(Awaited {
                folder: folder.clone(),
                mode: *mode,
                watched: false,
            });
        }
        if folder.is_dir() {
            (watcher.watch(folder, *mode))
                .map_err(|error| format!("couldn't watch {}: {error}", folder.display()))?;
            if let Some(made) = awaited.last_mut().filter(|made| made.folder == *folder) {
                made.watched = true;
            }
        }
    }
    let said = |out: &mut dyn Write, path: &Path| -> io::Result<()> {
        writeln!(out, "{}", path.display())?;
        out.flush()
    };
    for (folder, _) in folders {
        if said(&mut out, folder).is_err() {
            return Ok(());
        }
    }
    for path in seen {
        if let Some(made) = awaited.iter_mut().find(|made| made.folder == path) {
            made.arm(&mut watcher)?;
        }
        let under = folders.iter().any(|(folder, _)| path.starts_with(folder));
        if under && said(&mut out, &path).is_err() {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    use crossbeam_channel::Sender;

    use super::*;

    /// What a watch prints, a line at a time, until the test stops reading.
    struct Lines {
        line: Vec<u8>,
        to: Sender<String>,
    }

    impl Write for Lines {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            for byte in bytes {
                if *byte == b'\n' {
                    let line = String::from_utf8_lossy(&self.line).into_owned();
                    self.line.clear();
                    (self.to.send(line))
                        .map_err(|error| io::Error::new(io::ErrorKind::BrokenPipe, error))?;
                } else {
                    self.line.push(*byte);
                }
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn it_says_what_it_watches_then_each_change_until_no_one_reads() {
        let repository = Path::new(env!("KOYO_TARGET_DIR"))
            .join("test-workspace-watch")
            .join(std::process::id().to_string());
        drop(fs::remove_dir_all(&repository));
        fs::create_dir_all(repository.join("refs/heads")).unwrap();
        let repository = fs::canonicalize(repository).unwrap();
        let refs = repository.join("refs");
        let args = ["--recursive", refs.to_str().unwrap(), repository.to_str().unwrap()];
        let watched = folders(args.into_iter().map(str::to_owned)).unwrap();
        let (to, lines) = crossbeam_channel::unbounded();
        let watching = std::thread::spawn(move || {
            watch(&watched, Lines { line: Vec::new(), to })
        });
        let wait = Duration::from_secs(10);
        assert_eq!(lines.recv_timeout(wait).unwrap(), refs.display().to_string());
        assert_eq!(lines.recv_timeout(wait).unwrap(), repository.display().to_string());

        fs::write(repository.join("refs/heads/fix-login"), "0123\n").unwrap();
        let branch = repository.join("refs/heads/fix-login").display().to_string();
        while lines.recv_timeout(wait).unwrap() != branch {}
        drop(lines);
        fs::write(repository.join("packed-refs"), "").unwrap();
        assert_eq!(watching.join().unwrap(), Ok(()));
        assert!(folders(std::iter::empty()).is_err());
    }

    #[test]
    fn a_folder_not_there_yet_is_said_once_made_then_what_changes_in_it_and_nothing_beside_it() {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("test-workspace-watch-made")
            .join(std::process::id().to_string());
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(root.join("checkout")).unwrap();
        let checkout = fs::canonicalize(root.join("checkout")).unwrap();
        let koyo = checkout.join(".koyo");
        let args = ["--recursive", koyo.to_str().unwrap()];
        let watched = folders(args.into_iter().map(str::to_owned)).unwrap();
        let (to, lines) = crossbeam_channel::unbounded();
        let watching = std::thread::spawn(move || {
            watch(&watched, Lines { line: Vec::new(), to })
        });
        let wait = Duration::from_secs(10);
        let said = koyo.display().to_string();
        assert_eq!(lines.recv_timeout(wait).unwrap(), said);

        fs::write(checkout.join("README.md"), "beside it\n").unwrap();
        fs::create_dir(&koyo).unwrap();
        assert_eq!(lines.recv_timeout(wait).unwrap(), said);
        fs::write(koyo.join("koyo.yml"), "install: make\n").unwrap();
        let yml = koyo.join("koyo.yml").display().to_string();
        while lines.recv_timeout(wait).unwrap() != yml {}
        drop(lines);
        fs::write(koyo.join("flake.nix"), "{ }\n").unwrap();
        assert_eq!(watching.join().unwrap(), Ok(()));
        drop(fs::remove_dir_all(&root));
    }
}
