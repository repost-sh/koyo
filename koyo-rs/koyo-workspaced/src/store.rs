//! What the service keeps across runs, in its folder: the host's projects (`projects.json`),
//! each with the key it's known by (`docs/hosts.md` 3.1), the folder new worktrees go in
//! (`settings.json`), the moves from and to the host not yet settled (`moves.json`, `moves`), and
//! the worktrees removed here whose parked copies other hosts are still to be told of
//! (`removals.json`, `removals`).
//! Each file is JSON, replaced whole, so a crash leaves the file before or the file after and
//! never half of one; and written before what's kept in memory changes, so the two never differ.
//! A checkout's id is kept with the checkout (`record`).

mod moves;
mod removals;

use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use koyo_workspace_control::{Key, MoveId, WorkspaceDir};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub use self::moves::{Arrive, Arriving, Landing, Leave, Leaving, MovesFile};
pub use self::removals::Removal;
use self::removals::RemovalsFile;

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
}

/// The projects as written: by the store, or by a service from before keys (`Written::Path`).
#[derive(Default, Deserialize)]
struct WrittenFile {
    projects: Vec<Written>,
}

/// A project as written.
#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Kept(Kept),
    /// Its main checkout alone.
    Path(PathBuf),
}

impl Written {
    /// The project as the store keeps it. One written by its main checkout alone is known by a
    /// key minted now, as a repository with no remote is, until its remote is read
    /// (`Store::rekey`).
    fn kept(self) -> Kept {
        match self {
            Written::Kept(kept) => kept,
            Written::Path(path) => Kept::new(path, None),
        }
    }
}

impl Kept {
    /// The project whose main checkout is `path`, known by the key `remote` its repository's
    /// remote gives it, or with none by one minted now.
    fn new(path: PathBuf, remote: Option<String>) -> Kept {
        Kept {
            path,
            key: key(remote, None),
        }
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
pub(crate) fn minted() -> String {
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
    moves: MovesFile,
    removals: RemovalsFile,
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
            moves: read(&dir.moves())?,
            removals: read(&dir.removals())?,
            dir: dir.clone(),
        })
    }

    /// The service's folder.
    pub fn dir(&self) -> &WorkspaceDir {
        &self.dir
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
        self.update(|projects| {
            let adding = !projects.iter().any(|kept| kept.path == project);
            if adding {
                projects.push(Kept::new(project.to_owned(), remote));
            }
            adding
        })
    }

    /// Adds `project` last, known by `key`, a key another host gave it; unless it's there
    /// already. Whether it was added.
    pub fn adopt(&mut self, project: &Path, key: &Key) -> io::Result<bool> {
        self.update(|projects| {
            let adding = !projects.iter().any(|kept| kept.path == project);
            if adding {
                projects.push(Kept {
                    path: project.to_owned(),
                    key: key.clone(),
                });
            }
            adding
        })
    }

    /// Takes `project` off, with its key, if it's there. Whether it was taken off.
    pub fn remove(&mut self, project: &Path) -> io::Result<bool> {
        self.update(|projects| {
            let before = projects.len();
            projects.retain(|kept| kept.path != project);
            projects.len() != before
        })
    }

    /// Gives each project of `remotes` the key git just read its repository's remote gives it,
    /// if any (`key`): projects not the host's are passed over. Whether any key changed.
    pub fn rekey<P: AsRef<Path>>(
        &mut self,
        remotes: impl IntoIterator<Item = (P, Option<String>)>,
    ) -> io::Result<bool> {
        self.update(|projects| {
            let mut changed = false;
            for (project, remote) in remotes {
                let project = project.as_ref();
                if let Some(kept) = projects.iter_mut().find(|kept| kept.path == project) {
                    let now = key(remote, Some(&kept.key));
                    changed |= now != kept.key;
                    kept.key = now;
                }
            }
            changed
        })
    }

    /// Changes the projects as `edit` does, which says whether it changed them: written first
    /// when it did. Whether it did.
    fn update(&mut self, edit: impl FnOnce(&mut Vec<Kept>) -> bool) -> io::Result<bool> {
        let mut projects = self.projects.clone();
        if !edit(&mut projects.projects) {
            return Ok(false);
        }
        write(&self.dir.projects(), &projects)?;
        self.projects = projects;
        Ok(true)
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

    /// The moves from this host not yet settled.
    pub fn leaving(&self) -> &[Leaving] {
        &self.moves.leaving
    }

    /// The moves to this host not yet settled.
    pub fn arriving(&self) -> &[Arriving] {
        &self.moves.arriving
    }

    /// Keeps `leaving`, in place of the move of the same id if there's one.
    pub fn keep_leaving(&mut self, leaving: Leaving) -> io::Result<()> {
        self.edit_moves(|moves| {
            moves.leaving.retain(|kept| kept.id != leaving.id);
            moves.leaving.push(leaving);
        })
    }

    /// Lets go of the move `id` from this host.
    pub fn settled_leaving(&mut self, id: &MoveId) -> io::Result<()> {
        self.edit_moves(|moves| moves.leaving.retain(|kept| kept.id != *id))
    }

    /// Keeps `arriving`, in place of the move of the same id if there's one.
    pub fn keep_arriving(&mut self, arriving: Arriving) -> io::Result<()> {
        self.edit_moves(|moves| {
            moves.arriving.retain(|kept| kept.id != arriving.id);
            moves.arriving.push(arriving);
        })
    }

    /// Lets go of the move `id` to this host.
    pub fn settled_arriving(&mut self, id: &MoveId) -> io::Result<()> {
        self.edit_moves(|moves| moves.arriving.retain(|kept| kept.id != *id))
    }

    /// Changes the moves as `edit` does, written first.
    fn edit_moves(&mut self, edit: impl FnOnce(&mut MovesFile)) -> io::Result<()> {
        let mut moves = self.moves.clone();
        edit(&mut moves);
        write(&self.dir.moves(), &moves)?;
        self.moves = moves;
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
    let projects = (projects.into_iter())
        .map(|path| Kept::new(path, None))
        .collect();
    write(&dir.projects(), &ProjectsFile { projects })?;
    Ok(true)
}

/// The file at `path`; the empty value when there's none.
pub(crate) fn read<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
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
pub(crate) fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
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

    /// The projects file in the form the store writes it now.
    #[derive(Deserialize)]
    struct Current {
        projects: Vec<Kept>,
    }

    #[test]
    fn what_the_app_kept_is_carried_into_a_store_that_keeps_nothing_once_in_the_current_form() {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("ws-carry")
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&root);
        let dir = WorkspaceDir::at(root.join("workspace"));
        let kept = vec![PathBuf::from("/src/a"), PathBuf::from("/src/b")];
        let carried = carry_in(&dir, kept.clone(), Some("/work".into())).unwrap();
        let again = carry_in(&dir, vec!["/src/c".into()], None).unwrap();
        let written = serde_json::from_str::<Current>(&fs::read_to_string(dir.projects()).unwrap());
        let store = Store::load(&dir).unwrap();
        let mode = fs::metadata(dir.root()).unwrap().permissions().mode() & 0o777;
        let _ = fs::remove_dir_all(&root);
        assert!(carried);
        assert!(!again, "once");
        let written = written.unwrap().projects;
        assert!(written.iter().map(|project| &project.path).eq(&kept));
        let keys = written.iter().map(|project| &project.key);
        assert!(
            store.projects().map(|(_, key)| key).eq(keys),
            "minted as carried"
        );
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
        let keys =
            |store: &Store| -> Vec<Key> { store.projects().map(|(_, key)| key.clone()).collect() };
        let minted = keys(&Store::load(&dir).unwrap());
        let kept = keys(&Store::load(&dir).unwrap());
        let _ = fs::remove_dir_all(&root);
        assert!(matches!(
            minted[..],
            [Key::Minted { .. }, Key::Minted { .. }]
        ));
        assert_ne!(minted[0], minted[1], "each its own");
        assert_eq!(kept, minted, "minted once, and written");
    }
}
