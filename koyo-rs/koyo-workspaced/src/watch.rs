//! `koyo workspace watch [--recursive <folder>]... [<folder>]...`, Koyo's watcher of a worktree's
//! git, which the workspace service runs in the worktree's container (`docs/cloud.md` 3.2, E9):
//! it watches each folder it's given, one after `--recursive` with all that's under it, any other
//! alone, and prints a line for each, first each folder it watches, as anything there may have
//! changed before it watched, then each path that changes, until what reads it stops reading. A
//! change the system couldn't say counts as one to the first folder. It only reads, and a read
//! counts nothing.

use std::io::{self, Write};
use std::path::PathBuf;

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

/// Watches `folders`, printing to `out` a line for each, then one for each path that changes,
/// until `out` can't be written.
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
    for (folder, mode) in folders {
        (watcher.watch(folder, *mode))
            .map_err(|error| format!("couldn't watch {}: {error}", folder.display()))?;
    }
    let said = |out: &mut dyn Write, path: &PathBuf| -> io::Result<()> {
        writeln!(out, "{}", path.display())?;
        out.flush()
    };
    for (folder, _) in folders {
        if said(&mut out, folder).is_err() {
            return Ok(());
        }
    }
    for path in seen {
        if said(&mut out, &path).is_err() {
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
}
