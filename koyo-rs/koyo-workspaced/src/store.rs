//! What the service keeps across runs, in its folder: the host's projects (`projects.json`) and
//! the folder new worktrees go in (`settings.json`). Each file is JSON, replaced whole, so a
//! crash leaves the file before or the file after and never half of one; and written before
//! what's kept in memory changes, so the two never differ.

use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use koyo_workspace_control::WorkspaceDir;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectsFile {
    /// The projects' main checkouts, in order.
    projects: Vec<PathBuf>,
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
    /// What `dir` keeps; nothing when its files aren't there yet.
    pub fn load(dir: &WorkspaceDir) -> io::Result<Store> {
        Ok(Store {
            projects: read(&dir.projects())?,
            settings: read(&dir.settings())?,
            dir: dir.clone(),
        })
    }

    /// The projects' main checkouts, in order.
    pub fn projects(&self) -> &[PathBuf] {
        &self.projects.projects
    }

    pub fn has(&self, project: &Path) -> bool {
        self.projects
            .projects
            .iter()
            .any(|listed| listed == project)
    }

    /// Adds `project` last, unless it's there already. Whether it was added.
    pub fn add(&mut self, project: &Path) -> io::Result<bool> {
        if self.has(project) {
            return Ok(false);
        }
        let mut projects = self.projects.clone();
        projects.projects.push(project.to_owned());
        write(&self.dir.projects(), &projects)?;
        self.projects = projects;
        Ok(true)
    }

    /// Takes `project` off, if it's there. Whether it was taken off.
    pub fn remove(&mut self, project: &Path) -> io::Result<bool> {
        if !self.has(project) {
            return Ok(false);
        }
        let mut projects = self.projects.clone();
        projects.projects.retain(|listed| listed != project);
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
    write(&dir.projects(), &ProjectsFile { projects })?;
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
        assert_eq!(store.projects(), kept);
        assert_eq!(store.worktrees_dir(), Some(Path::new("/work")));
        assert_eq!(mode, 0o700);
    }
}
