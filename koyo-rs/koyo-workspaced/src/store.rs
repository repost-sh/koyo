//! What the service keeps across runs, in its folder: the host's projects (`projects.json`),
//! each with the key it's known by and the ids it gave its checkouts (`docs/hosts.md` 3.1, 3.2),
//! and the folder new worktrees go in (`settings.json`). Each file is JSON, replaced whole, so a
//! crash leaves the file before or the file after and never half of one; and written before
//! what's kept in memory changes, so the two never differ.

use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use koyo_workspace_control::{Key, WorkspaceDir, WorktreeId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct ProjectsFile {
    /// The projects, in order.
    projects: Vec<Kept>,
}

/// A project as the store keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// Its main checkout, or the repository itself when it is bare.
    path: PathBuf,
    /// What it's known by: the key its repository's remote gave it when git was last read, or,
    /// with no remote then, the one the host minted for it.
    key: Key,
    /// Its checkouts as git last listed them, each with the id it was given.
    worktrees: Vec<Checkout>,
}

/// A checkout of a project, and the id the host gave it the first time it listed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Checkout {
    path: PathBuf,
    id: WorktreeId,
}

/// The projects as written: by the store, or by the app or a service from before keys and ids
/// (`carry_in`).
#[derive(Default, Serialize, Deserialize)]
struct WrittenFile {
    projects: Vec<Written>,
}

/// A project as written.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Kept(Kept),
    /// Its main checkout alone.
    Path(PathBuf),
}

impl Written {
    /// The project as the store keeps it. One written by its main checkout alone is known by a
    /// key minted now, as a repository with no remote is, until its remote is read
    /// (`Store::rekey`), and has no checkout given an id yet.
    fn kept(self) -> Kept {
        match self {
            Written::Kept(kept) => kept,
            Written::Path(path) => Kept::new(path, None),
        }
    }
}

impl Kept {
    /// The project whose main checkout is `path`, known by the key `remote` its repository's
    /// remote gives it, or with none by one minted now, with no checkout given an id yet.
    fn new(path: PathBuf, remote: Option<String>) -> Kept {
        Kept {
            path,
            key: key(remote, None),
            worktrees: Vec::new(),
        }
    }

    /// The id the checkout at `path` was given, if it was.
    fn id(&self, path: &Path) -> Option<WorktreeId> {
        (self.worktrees.iter())
            .find(|checkout| checkout.path == path)
            .map(|checkout| checkout.id.clone())
    }
}

/// The key a project known by `was`, if by any yet, is known by now that git reads `remote` as
/// the key its repository's remote gives it: that one; with none, the one the host minted for
/// it, kept, or minted now when it was known by a remote's.
fn key(remote: Option<String>, was: Option<&Key>) -> Key {
    match (remote, was) {
        (Some(remote), _) => Key::Remote { remote },
        (None, Some(minted @ Key::Minted { .. })) => minted.clone(),
        (None, _) => Key::Minted { id: minted() },
    }
}

/// A new key or id: a version 7 UUID, which sorts as they were made, as the agent host's ids.
fn minted() -> String {
    uuid::Uuid::now_v7().to_string()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsFile {
    /// Where new worktrees go; the host's default when there's none.
    #[serde(default)]
    worktrees_dir: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Store {
    dir: WorkspaceDir,
    projects: ProjectsFile,
    settings: SettingsFile,
}

impl Store {
    /// What `dir` keeps; nothing when its files aren't there yet. Projects written by their main
    /// checkouts alone are given their keys (`Written::kept`), and written so at once, so each
    /// is known by its key from the first report on.
    pub fn load(dir: &WorkspaceDir) -> io::Result<Store> {
        let written: WrittenFile = read(&dir.projects())?;
        let carried = (written.projects.iter()).any(|project| matches!(project, Written::Path(_)));
        let projects = ProjectsFile {
            projects: written.projects.into_iter().map(Written::kept).collect(),
        };
        if carried {
            write(&dir.projects(), &projects)?;
        }
        Ok(Store {
            projects,
            settings: read(&dir.settings())?,
            dir: dir.clone(),
        })
    }

    /// The projects' main checkouts, each with the key it's known by, in order.
    pub fn projects(&self) -> impl Iterator<Item = (&Path, &Key)> {
        (self.projects.projects.iter()).map(|kept| (kept.path.as_path(), &kept.key))
    }

    /// The key `project` is known by; none when it isn't one of the host's.
    pub fn key(&self, project: &Path) -> Option<&Key> {
        (self.projects())
            .find(|(listed, _)| *listed == project)
            .map(|(_, key)| key)
    }

    pub fn has(&self, project: &Path) -> bool {
        self.key(project).is_some()
    }

    /// Adds `project` last, known by the key `remote` its repository's remote gives it, or with
    /// none by one minted now; unless it's there already. Whether it was added.
    pub fn add(&mut self, project: &Path, remote: Option<String>) -> io::Result<bool> {
        if self.has(project) {
            return Ok(false);
        }
        let mut projects = self.projects.clone();
        (projects.projects).push(Kept::new(project.to_owned(), remote));
        write(&self.dir.projects(), &projects)?;
        self.projects = projects;
        Ok(true)
    }

    /// Takes `project` off, with its key and its checkouts' ids, if it's there. Whether it was
    /// taken off.
    pub fn remove(&mut self, project: &Path) -> io::Result<bool> {
        if !self.has(project) {
            return Ok(false);
        }
        let mut projects = self.projects.clone();
        projects.projects.retain(|kept| kept.path != project);
        write(&self.dir.projects(), &projects)?;
        self.projects = projects;
        Ok(true)
    }

    /// Gives each project of `remotes` the key git just read its repository's remote gives it,
    /// if any (`key`): projects not the host's are passed over. Whether any key changed.
    pub fn rekey<P: AsRef<Path>>(
        &mut self,
        remotes: impl IntoIterator<Item = (P, Option<String>)>,
    ) -> io::Result<bool> {
        let mut projects = self.projects.clone();
        for (project, remote) in remotes {
            let project = project.as_ref();
            if let Some(kept) = (projects.projects.iter_mut()).find(|kept| kept.path == project) {
                kept.key = key(remote, Some(&kept.key));
            }
        }
        if projects == self.projects {
            return Ok(false);
        }
        write(&self.dir.projects(), &projects)?;
        self.projects = projects;
        Ok(true)
    }

    /// The ids of `project`'s checkouts at `paths`, all git lists now, in their order: each the
    /// one it was given, or one minted now for a checkout listed the first time; a checkout git
    /// no longer lists loses its id. None when `project` isn't one of the host's.
    pub fn identify(
        &mut self,
        project: &Path,
        paths: &[&Path],
    ) -> io::Result<Option<Vec<WorktreeId>>> {
        self.change(project, |kept| {
            let listed: Vec<Checkout> = (paths.iter())
                .map(|path| Checkout {
                    path: path.to_path_buf(),
                    id: kept.id(path).unwrap_or_else(|| WorktreeId(minted())),
                })
                .collect();
            let ids = listed.iter().map(|checkout| checkout.id.clone()).collect();
            kept.worktrees = listed;
            ids
        })
    }

    /// The id of `project`'s checkout at `path`, just made: the one it was given if it was
    /// listed already, else one minted now. None when `project` isn't one of the host's.
    pub fn id(&mut self, project: &Path, path: &Path) -> io::Result<Option<WorktreeId>> {
        self.change(project, |kept| {
            kept.id(path).unwrap_or_else(|| {
                let id = WorktreeId(minted());
                kept.worktrees.push(Checkout {
                    path: path.to_owned(),
                    id: id.clone(),
                });
                id
            })
        })
    }

    /// Forgets the checkout `worktree` of `project`, which is gone, so a checkout made later in
    /// its folder gets an id of its own.
    pub fn forget(&mut self, project: &Path, worktree: &WorktreeId) -> io::Result<()> {
        self.change(project, |kept| {
            kept.worktrees.retain(|checkout| checkout.id != *worktree);
        })
        .map(drop)
    }

    /// Changes `project` as `change` does, and gives what it gives: the projects are written
    /// first when that changed them. None when `project` isn't one of the host's.
    fn change<T>(
        &mut self,
        project: &Path,
        change: impl FnOnce(&mut Kept) -> T,
    ) -> io::Result<Option<T>> {
        let mut projects = self.projects.clone();
        let Some(kept) = (projects.projects.iter_mut()).find(|kept| kept.path == project) else {
            return Ok(None);
        };
        let given = change(kept);
        if projects != self.projects {
            write(&self.dir.projects(), &projects)?;
            self.projects = projects;
        }
        Ok(Some(given))
    }

    /// Where new worktrees go, if the host was told.
    pub fn worktrees_dir(&self) -> Option<&Path> {
        self.settings.worktrees_dir.as_deref()
    }

    pub fn set_worktrees_dir(&mut self, dir: Option<PathBuf>) -> io::Result<()> {
        let settings = SettingsFile { worktrees_dir: dir };
        write(&self.dir.settings(), &settings)?;
        self.settings = settings;
        Ok(())
    }
}

/// Gives the store in `dir`, while it keeps nothing, what the app kept before the host did: the
/// projects' main checkouts, in order, and the folder new worktrees go in, if one was chosen.
/// Whether it did: a store that keeps anything took what the app kept already, or never needed
/// it. Run before the service first starts in `dir`, which reads it as it starts.
pub fn carry_in(
    dir: &WorkspaceDir,
    projects: Vec<PathBuf>,
    worktrees_dir: Option<PathBuf>,
) -> io::Result<bool> {
    if dir.projects().exists() || dir.settings().exists() {
        return Ok(false);
    }
    fs::create_dir_all(dir.root())?;
    fs::set_permissions(dir.root(), Permissions::from_mode(0o700))?;
    write(&dir.settings(), &SettingsFile { worktrees_dir })?;
    let projects = projects.into_iter().map(Written::Path).collect();
    write(&dir.projects(), &WrittenFile { projects })?;
    Ok(true)
}

/// The file at `path`; the empty value when there's none.
fn read<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| {
            io::Error::new(
                ErrorKind::InvalidData,
                format!("{} doesn't read: {error}", path.display()),
            )
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

/// Writes `value` beside `path`, readable by its user alone, and moves it into place.
fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    let fresh = path.with_extension("json.new");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&fresh)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&fresh, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_app_kept_is_carried_into_a_store_that_keeps_nothing_once() {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("ws-carry")
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&root);
        let dir = WorkspaceDir::at(root.join("workspace"));
        let kept = vec![PathBuf::from("/src/a"), PathBuf::from("/src/b")];
        let carried = carry_in(&dir, kept.clone(), Some("/work".into())).unwrap();
        let again = carry_in(&dir, vec!["/src/c".into()], None).unwrap();
        let store = Store::load(&dir).unwrap();
        let mode = fs::metadata(dir.root()).unwrap().permissions().mode() & 0o777;
        let _ = fs::remove_dir_all(&root);
        assert!(carried);
        assert!(!again, "once");
        assert!(store.projects().map(|(path, _)| path).eq(&kept));
        assert_eq!(store.worktrees_dir(), Some(Path::new("/work")));
        assert_eq!(mode, 0o700);
    }

    #[test]
    fn projects_written_by_their_main_checkouts_alone_are_kept_with_keys_minted_for_them() {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("ws-old")
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&root);
        let dir = WorkspaceDir::at(root.join("workspace"));
        fs::create_dir_all(dir.root()).unwrap();
        fs::write(dir.projects(), r#"{"projects": ["/src/a", "/src/b"]}"#).unwrap();
        let (a, side, next) = (
            Path::new("/src/a"),
            Path::new("/w/side"),
            Path::new("/w/next"),
        );
        let keys =
            |store: &Store| -> Vec<Key> { store.projects().map(|(_, key)| key.clone()).collect() };
        let mut store = Store::load(&dir).unwrap();
        let minted = keys(&store);
        let ids = store.identify(a, &[a, side]).unwrap().unwrap();

        let mut again = Store::load(&dir).unwrap();
        let kept = keys(&again);
        let later = again.identify(a, &[side, next]).unwrap().unwrap();
        let _ = fs::remove_dir_all(&root);
        assert!(matches!(
            minted[..],
            [Key::Minted { .. }, Key::Minted { .. }]
        ));
        assert_ne!(minted[0], minted[1], "each its own");
        assert_eq!(kept, minted, "minted once, and written");
        assert_eq!(later[0], ids[1], "the same id on every listing");
        assert!(
            !ids.contains(&later[1]),
            "a checkout listed the first time, a new id"
        );
    }
}
