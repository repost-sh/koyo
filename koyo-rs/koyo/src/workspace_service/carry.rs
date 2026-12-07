//! What the app kept of the host's settings before the host's service did, carried into the
//! service's store once (`docs/remote.md` 7.2): the projects in the sidebar, the settings file's
//! `projects`, and the folder new worktrees go in, its `worktrees_dir`. They're read as the file
//! holds them, before the app's next save drops them (`settings/migration.rs`), and carried only
//! into a store that keeps nothing yet: at the first launch after the service took them over,
//! and never again.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use koyo_workspace_control::WorkspaceDir;
use serde::Deserialize;

use crate::blocking::Blocking;

/// What the settings file kept that's the host's now.
#[derive(Default, Deserialize)]
struct Kept {
    #[serde(default)]
    projects: Vec<PathBuf>,
    #[serde(default)]
    worktrees_dir: Option<PathBuf>,
}

/// Carries what the settings file at `settings` kept of the host's into the store of the
/// service in `dir`, unless that keeps something already, and gives back the projects it carried.
/// A file that isn't there kept nothing; one that doesn't read is left for a launch that reads it.
pub(super) fn carry(settings: &Path, dir: &WorkspaceDir, _: Blocking<'_>) -> Vec<PathBuf> {
    let kept = match std::fs::read(settings) {
        Ok(bytes) => match serde_json::from_slice::<Kept>(&bytes) {
            Ok(kept) => kept,
            Err(error) => {
                log::warn!("not carrying {} to the host: {error}", settings.display());
                return Vec::new();
            }
        },
        Err(error) if error.kind() == ErrorKind::NotFound => Kept::default(),
        Err(error) => {
            log::warn!("not carrying {} to the host: {error}", settings.display());
            return Vec::new();
        }
    };
    let projects = kept.projects.clone();
    match koyo_workspaced::carry_in(dir, kept.projects, kept.worktrees_dir) {
        Ok(true) => {
            log::info!("carried {} projects to the workspace service", projects.len());
            projects
        }
        Ok(false) => Vec::new(),
        Err(error) => {
            log::warn!("couldn't carry the projects to the workspace service: {error}");
            Vec::new()
        }
    }
}
