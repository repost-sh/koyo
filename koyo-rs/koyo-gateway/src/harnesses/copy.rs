//! The server copy's synced files, as a worktree's container on a server takes them
//! (`docs/cloud.md` 3.3): what `Taking` wrote into Koyo's copies' folders, read on the list
//! (`list`) and named as it names them, each file at its place under the copies' folder, which a
//! container's home mirrors, and each listed key of a file a harness shares with other programs,
//! the `mcpServers` of Claude Code's global config, as its JSON; a watch of those files, which
//! says when the main machine changed one; and the splice of such a key into the file it's in,
//! run by Koyo's own program inside the container, under the harness's own lock, as a host takes
//! it, so it never writes over what a running Claude Code writes.

use std::ffi::OsString;
use std::fs;
use std::path::Path;

use crossbeam_channel::{Receiver, select};
use koyo_daemon::harnesses::{Copies, Harness};

use super::list::{Home, Place};
use super::scan::{Found, Scanner, Seen, keyed, watched};
use super::write;
use crate::watch::{Changed, Watch, canonical, settle};

/// A listed file of the server copy's, as a container takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncedFile {
    /// Its name on the list: `claude/CLAUDE.md`, `claude/mcpServers`.
    pub name: String,
    pub placed: Placed,
    /// What it holds; a key's JSON.
    pub bytes: Vec<u8>,
    pub executable: bool,
}

/// Where a synced file goes in a container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placed {
    /// A file at this path under the container's home, whose harnesses' folders are where the
    /// copies' are under their folder.
    File(String),
    /// A key of a file a harness shares with other programs, spliced in inside the container
    /// ([`splice`]).
    Key,
}

/// The server copy's listed files as they are now.
pub struct CopyFiles {
    pub files: Vec<SyncedFile>,
    found: Found,
    /// The names found that couldn't be read once found.
    unread: Vec<String>,
}

impl CopyFiles {
    /// Whether what `name` holds isn't known, as it couldn't be read: neither there nor gone.
    pub fn unknown(&self, name: &str) -> bool {
        self.found.seen(name) == Seen::Unknown || self.unread.iter().any(|unread| unread == name)
    }
}

/// The listed files of the copies in the data folder `data`, with what each holds now.
///
/// # Errors
/// The copies' home that can't be read.
pub fn of_copy(data: &Path) -> Result<CopyFiles, String> {
    let home = copy_home(data)?;
    let root = canonical(Copies::in_data(data).root());
    let found = Scanner::default().scan(&home);
    let mut files = Vec::new();
    let mut unread = Vec::new();
    for (name, local) in &found.files {
        let read = match home.list.place(name) {
            Some(Place::File { path, .. }) => file_under(&root, &path),
            Some(Place::Key { file, key }) => keyed(&home, file, key)
                .and_then(|keyed| keyed.ok_or_else(|| format!("{key} went")))
                .map(|(_, bytes)| (Placed::Key, bytes)),
            None => continue,
        };
        match read {
            Ok((placed, bytes)) => files.push(SyncedFile {
                name: name.clone(),
                placed,
                bytes,
                executable: local.holds.executable,
            }),
            Err(error) => {
                log::warn!("couldn't read {name} of the harnesses' copies: {error}");
                unread.push(name.clone());
            }
        }
    }
    Ok(CopyFiles {
        files,
        found,
        unread,
    })
}

/// The file at `path`, under the copies' folder `root`: where it goes, and what it holds.
fn file_under(root: &Path, path: &Path) -> Result<(Placed, Vec<u8>), String> {
    let under = (path.strip_prefix(root)).map_err(|error| format!("{}: {error}", path.display()))?;
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    Ok((Placed::File(under.to_string_lossy().into_owned()), bytes))
}

/// The copies of the data folder `data` as their harnesses find their files: their folder as the
/// home, and each harness's folder in it as the copies are given it.
fn copy_home(data: &Path) -> Result<Home, String> {
    let copies = Copies::in_data(data);
    let mut environment: Vec<(OsString, OsString)> = (copies.given().vars.into_iter())
        .map(|(name, value)| (name.into(), value.into()))
        .collect();
    environment.push(("HOME".into(), copies.root().into()));
    let on_hosts: Vec<Harness> = Harness::on_hosts().collect();
    Home::of(data, &environment, &on_hosts)
}

/// A watch of the server copy's listed files.
pub struct CopyWatch {
    home: Home,
    scanner: Scanner,
    watch: Watch,
    seen: Receiver<Changed>,
}

impl CopyWatch {
    /// A watch of the listed files of the copies in the data folder `data`, armed.
    ///
    /// # Errors
    /// The copies' home that can't be read, or a watch the system refuses.
    pub fn new(data: &Path) -> Result<CopyWatch, String> {
        let (changes, seen) = crossbeam_channel::unbounded();
        let watch = Watch::new(changes).map_err(|error| format!("couldn't watch: {error}"))?;
        let mut copy = CopyWatch {
            home: copy_home(data)?,
            scanner: Scanner::default(),
            watch,
            seen,
        };
        copy.arm();
        Ok(copy)
    }

    /// Waits for a change to what it watches to settle, then watches the list as it is now:
    /// whether one came before `stop` said anything or ended.
    pub fn wait(&mut self, stop: &Receiver<()>) -> bool {
        let first = select! {
            recv(self.seen) -> first => first,
            recv(stop) -> _ => return false,
        };
        let Ok(first) = first else {
            return false;
        };
        drop(settle(first, &self.seen));
        self.arm();
        true
    }

    fn arm(&mut self) {
        let found = self.scanner.scan(&self.home);
        let (paths, whole) = watched(&self.home, &found);
        self.watch.arm(&paths, &whole);
    }
}

/// Splices `value`, the JSON of the listed key `name` (`claude/mcpServers`), into the file it's
/// in, as the harnesses find it in the environment `environment`, under the harness's own lock,
/// every other key as it was, as a host takes it; `None` takes the key out. `data` is Koyo's
/// folder there, of whose accounts store nothing is read or written.
///
/// # Errors
/// A name that's no listed key, a value that isn't JSON, the lock that stayed held, a file that
/// isn't a JSON object, or the write's.
pub fn splice(
    name: &str,
    value: Option<&[u8]>,
    environment: &[(OsString, OsString)],
    data: &Path,
) -> Result<(), String> {
    let on_hosts: Vec<Harness> = Harness::on_hosts().collect();
    let home = Home::of(data, environment, &on_hosts)?;
    match home.list.place(name) {
        Some(Place::Key { file, key }) => write::key(&home.env, file, key, value),
        _ => Err(format!("{name} is no key of a file a harness shares")),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("KOYO_TARGET_DIR"))
            .join("test-harness-copy")
            .join(format!("{name}-{}", std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn the_copy_s_listed_files_go_under_a_container_s_home_and_its_key_as_json() {
        let data = scratch("of-copy");
        let copies = data.join("harnesses");
        put(&copies.join(".claude/CLAUDE.md"), "rules\n");
        put(&copies.join(".claude/skills/x/SKILL.md"), "skill\n");
        put(&copies.join(".claude/projects/p/t.jsonl"), "{}\n");
        let config = json!({"mcpServers": {"a": {"command": "a"}}, "userID": "never-carried"});
        put(&copies.join(".claude/.claude.json"), &config.to_string());
        put(&copies.join(".config/opencode/opencode.json"), "{}\n");

        let copy = of_copy(&data).unwrap();
        let said: Vec<(&str, &Placed)> =
            (copy.files.iter()).map(|file| (file.name.as_str(), &file.placed)).collect();
        let file = |path: &str| Placed::File(path.to_owned());
        assert_eq!(said, [
            ("claude/CLAUDE.md", &file(".claude/CLAUDE.md")),
            ("claude/mcpServers", &Placed::Key),
            ("claude/skills/x/SKILL.md", &file(".claude/skills/x/SKILL.md")),
            ("opencode/opencode.json", &file(".config/opencode/opencode.json")),
        ]);
        let key: Value = serde_json::from_slice(&copy.files[1].bytes).unwrap();
        assert_eq!(key, config["mcpServers"]);
        assert_eq!(copy.files[0].bytes, b"rules\n");
        assert!(!copy.unknown("claude/settings.json"));
    }

    #[test]
    fn the_splice_waits_for_claude_code_s_lock_and_keeps_every_other_key() {
        let home = scratch("splice");
        let folder = home.join(".claude");
        put(&folder.join(".claude.json"), &json!({"userID": "kept"}).to_string());
        let environment: Vec<(OsString, OsString)> = vec![
            ("HOME".into(), home.clone().into()),
            ("CLAUDE_CONFIG_DIR".into(), folder.clone().into()),
        ];
        let lock = folder.join(".claude.json.lock");
        fs::create_dir(&lock).unwrap();

        let (done, spliced) = crossbeam_channel::bounded(1);
        let data = home.join(".koyo");
        let given = environment.clone();
        std::thread::spawn(move || {
            let value = json!({"a": {"command": "a"}}).to_string();
            let ended = splice("claude/mcpServers", Some(value.as_bytes()), &given, &data);
            done.send(ended).unwrap();
        });
        let early = spliced.recv_timeout(Duration::from_millis(500));
        assert!(early.is_err(), "spliced while Claude Code held its lock: {early:?}");
        fs::remove_dir(&lock).unwrap();
        spliced.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();

        let config: Value =
            serde_json::from_str(&fs::read_to_string(folder.join(".claude.json")).unwrap())
                .unwrap();
        assert_eq!(config, json!({"userID": "kept", "mcpServers": {"a": {"command": "a"}}}));
        let refused = splice("claude/CLAUDE.md", None, &environment, &home.join(".koyo"));
        assert_eq!(refused, Err("claude/CLAUDE.md is no key of a file a harness shares".into()));
    }
}
