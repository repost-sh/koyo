//! What the listed files hold on this machine (`list`): each file's hash, whether it runs as a
//! program, and its modification time, read through links, as the harness reads them. A link
//! is followed, to a folder or a file, and what it leads to is the listed file's; a link whose
//! target is missing is skipped and said in the log, once, and what's under it isn't known, so
//! nothing is recorded of it. A folder reached twice, a link back up the tree among them, is
//! read once. A file is hashed again only when its size or modification time moved since it
//! last was.
//!
//! What can't be read this time, a folder the system refuses or a global config that doesn't
//! parse, isn't known: nothing is recorded or written of it until it can be.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use koyo_gateway_control::contents::Hashing;
use koyo_gateway_control::{Record, Sha256, Value};
use serde::{Deserialize, Serialize};

use super::list::{Entry, Home, Is, KeyedFile, Place, carried};
use crate::watch::canonical;

/// What a listed file holds: its contents, by their hash, and whether it runs as a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holds {
    pub sha256: Sha256,
    pub executable: bool,
}

/// What a record says a file holds, or `None` for removed; an error for a value that isn't a
/// file's.
pub fn says(record: &Record) -> Result<Option<Holds>, String> {
    match *record.value() {
        Value::Removed => Ok(None),
        Value::Contents {
            sha256, executable, ..
        } => Ok(Some(Holds { sha256, executable })),
        Value::Bytes(_) => Err(format!(
            "{} by {} isn't a file's record",
            record.key(),
            record.device()
        )),
    }
}

/// A listed file here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub holds: Holds,
    /// When it was last modified, in milliseconds since the Unix epoch.
    pub modified: u64,
}

/// What a listed name is here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Here(Local),
    Absent,
    /// It couldn't be read: what it holds isn't known.
    Unknown,
}

/// What a scan of the whole list found.
#[derive(Default)]
pub struct Found {
    pub files: BTreeMap<String, Local>,
    /// The names, and the starts of names, of what couldn't be read.
    unknown: Vec<String>,
    /// What the links in the listed folders lead to, which a watch of the list watches too,
    /// with the name, or for a folder the start of the names, it's on the list by.
    pub led_to: BTreeMap<PathBuf, Led>,
}

/// What a link on the list leads to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Led {
    /// A file, on the list by this name.
    File(String),
    /// A folder, whose files' names start with this.
    Folder(String),
}

impl Found {
    /// What `name` is, as the scan found it.
    pub fn seen(&self, name: &str) -> Seen {
        let unknown = self.unknown.iter().any(|start| {
            name == start
                || name
                    .strip_prefix(start.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        });
        match self.files.get(name) {
            _ if unknown => Seen::Unknown,
            Some(local) => Seen::Here(*local),
            None => Seen::Absent,
        }
    }
}

/// Reads the list, keeping each file's hash with the size and time it was taken at.
#[derive(Default)]
pub struct Scanner {
    hashes: HashMap<PathBuf, (u64, SystemTime, Sha256)>,
    /// The links found with no target, said once each.
    dangling: BTreeSet<PathBuf>,
}

impl Scanner {
    /// What every listed file holds now.
    pub fn scan(&mut self, home: &Home) -> Found {
        let mut found = Found::default();
        let mut visited = BTreeSet::new();
        for Entry { name, is } in home.list.entries() {
            let seen = match is {
                Is::File(path) => self.file(&path),
                Is::Key(file, key) => keyed_seen(home, file, key),
                Is::Folder(path, except) => {
                    self.folder(&name, &path, except, &mut found, &mut visited);
                    continue;
                }
            };
            match seen {
                Seen::Here(local) => {
                    found.files.insert(name, local);
                }
                Seen::Absent => {}
                Seen::Unknown => found.unknown.push(name),
            }
        }
        self.dangling.retain(|link| fs::symlink_metadata(link).is_ok());
        found
    }

    /// What the listed name at `place` is now.
    pub fn seen(&mut self, home: &Home, place: &Place) -> Seen {
        match place {
            Place::File { path, .. } => self.file(path),
            Place::Key { file, key } => keyed_seen(home, *file, key),
        }
    }

    /// The file at `path`, through a link there.
    fn file(&mut self, path: &Path) -> Seen {
        match fs::metadata(path) {
            Ok(meta) if meta.is_file() => self.hashed(path, &meta),
            Ok(_) => Seen::Unknown,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if fs::symlink_metadata(path).is_ok() {
                    self.dangles(path);
                    Seen::Unknown
                } else {
                    Seen::Absent
                }
            }
            Err(error) => {
                log::warn!("couldn't read {}: {error}", path.display());
                Seen::Unknown
            }
        }
    }

    /// Every file in the folder `dir`, named under `name`, but those `except` names and those
    /// never carried.
    fn folder(
        &mut self,
        name: &str,
        dir: &Path,
        except: &[&str],
        found: &mut Found,
        visited: &mut BTreeSet<PathBuf>,
    ) {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(error) => {
                log::warn!("couldn't read {}: {error}", dir.display());
                found.unknown.push(name.to_owned());
                return;
            }
        };
        if !visited.insert(canonical(dir)) {
            return;
        }
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(file_name) = file_name.to_str() else {
                log::warn!("skipped {}: its name isn't UTF-8", entry.path().display());
                continue;
            };
            if except.contains(&file_name) || !carried(file_name) {
                continue;
            }
            let (path, child) = (entry.path(), format!("{name}/{file_name}"));
            let link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
            match fs::metadata(&path) {
                Ok(meta) if meta.is_dir() => {
                    if link {
                        found.led_to.insert(canonical(&path), Led::Folder(child.clone()));
                    }
                    self.folder(&child, &path, &[], found, visited);
                }
                Ok(meta) if meta.is_file() => {
                    if link {
                        found.led_to.insert(canonical(&path), Led::File(child.clone()));
                    }
                    match self.hashed(&path, &meta) {
                        Seen::Here(local) => {
                            found.files.insert(child, local);
                        }
                        Seen::Absent | Seen::Unknown => found.unknown.push(child),
                    }
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound && link => {
                    self.dangles(&path);
                    found.unknown.push(child);
                }
                Err(error) => {
                    log::warn!("couldn't read {}: {error}", path.display());
                    found.unknown.push(child);
                }
            }
        }
    }

    /// The file at `path`, whose metadata is `meta`: hashed again only if it moved since.
    fn hashed(&mut self, path: &Path, meta: &Metadata) -> Seen {
        let Ok(modified) = meta.modified() else {
            return Seen::Unknown;
        };
        let size = meta.len();
        let sha256 = match self.hashes.get(path) {
            Some((was, at, sha256)) if *was == size && *at == modified => *sha256,
            _ => match hash(path) {
                Ok(sha256) => {
                    self.hashes.insert(path.to_owned(), (size, modified, sha256));
                    sha256
                }
                Err(error) => {
                    log::warn!("couldn't read {}: {error}", path.display());
                    return Seen::Unknown;
                }
            },
        };
        let executable = meta.permissions().mode() & 0o111 != 0;
        Seen::Here(Local {
            holds: Holds { sha256, executable },
            modified: millis(modified),
        })
    }

    fn dangles(&mut self, link: &Path) {
        if self.dangling.insert(link.to_owned()) {
            log::warn!(
                "skipped {}: the link's target isn't there",
                link.display()
            );
        }
    }
}

/// The hash of the file at `path`, read a piece at a time.
fn hash(path: &Path) -> io::Result<Sha256> {
    copy_hashing(File::open(path)?, &mut io::sink()).map(|(sha256, _)| sha256)
}

/// Copies `from` into `into` a piece at a time, hashing it as it goes: its hash and its size.
pub fn copy_hashing(mut from: impl Read, into: &mut impl Write) -> io::Result<(Sha256, u64)> {
    let mut hashing = Hashing::new();
    let mut piece = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let read = from.read(&mut piece)?;
        if read == 0 {
            return Ok((hashing.finish(), size));
        }
        hashing.update(&piece[..read]);
        into.write_all(&piece[..read])?;
        size += read as u64;
    }
}

/// What a watch of the list in `home` watches as it is now: each listed file, and each place a
/// listed key's file may be, alone; each listed folder whole; and what the links `found` found
/// lead to.
pub fn watched(home: &Home, found: &Found) -> (BTreeSet<PathBuf>, BTreeSet<PathBuf>) {
    let mut paths = BTreeSet::new();
    let mut whole = BTreeSet::new();
    for entry in home.list.entries() {
        match entry.is {
            Is::File(file) => {
                paths.insert(file);
            }
            Is::Key(file, _) => paths.extend(file.sought(&home.env)),
            Is::Folder(dir, _) => {
                whole.insert(dir);
            }
        }
    }
    for (target, led) in &found.led_to {
        match led {
            Led::File(_) => paths.insert(target.clone()),
            Led::Folder(_) => whole.insert(target.clone()),
        };
    }
    (paths, whole)
}

/// What `key` of `file` is in `home` now.
fn keyed_seen(home: &Home, file: KeyedFile, key: &str) -> Seen {
    match keyed(home, file, key) {
        Ok(Some((local, _))) => Seen::Here(local),
        Ok(None) => Seen::Absent,
        Err(error) => {
            log::warn!("{error}");
            Seen::Unknown
        }
    }
}

/// `key` of `file` in `home`, as the bytes of its JSON, and the file's modification time;
/// `None` when the file or the key isn't there, an error when the file can't be read or isn't a
/// JSON object.
pub fn keyed(home: &Home, file: KeyedFile, key: &str) -> Result<Option<(Local, Vec<u8>)>, String> {
    let Some(value) = file.read(&home.env, key)? else {
        return Ok(None);
    };
    let bytes = serde_json::to_vec(&value)
        .map_err(|error| format!("couldn't write {key} out: {error}"))?;
    let modified = (fs::metadata(file.path(&home.env)).and_then(|meta| meta.modified()))
        .map_or(0, millis);
    let holds = Holds {
        sha256: Sha256::of(&bytes),
        executable: false,
    };
    let local = Local { holds, modified };
    Ok(Some((local, bytes)))
}

/// `time` in milliseconds since the Unix epoch.
pub fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}
