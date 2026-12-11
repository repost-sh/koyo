//! How long each step of a project's makings and saves took the last times they ran
//! (`timings.json`, `docs/cloud.md` 6.1, 6.3), so a step under way says what's left of it and of
//! the steps after it. A step's time is the middle of its last [`KEPT`].

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use koyo_gateway_control::kept;
use serde::{Deserialize, Serialize};

use super::Store;

/// How many of a step's last times are kept.
pub const KEPT: usize = 5;

/// The file's whole content: each project's steps, by its repository on the host, each with its
/// last times, in seconds, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimingsFile {
    #[serde(default)]
    pub projects: BTreeMap<PathBuf, BTreeMap<Timed, Vec<u64>>>,
}

/// A step of a making or a save, as it's timed: a making's container and a save's trial are
/// steps of their own, the rest the same step wherever it's taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Timed {
    Environment,
    Container,
    Trial,
    Install,
    Services,
    Start,
    Branch,
}

impl Store {
    /// How long `step` of the project at `project` takes, as the last times it ran say: the
    /// middle of them; none before it ran.
    pub fn takes(&self, project: &Path, step: Timed) -> Option<u64> {
        let times = self.timings.projects.get(project)?.get(&step)?;
        let mut sorted = times.clone();
        sorted.sort_unstable();
        sorted.get(sorted.len() / 2).copied()
    }

    /// Notes that `step` of the project at `project` took `seconds`, its oldest time let go of
    /// once it has more than [`KEPT`].
    pub fn took(&mut self, project: &Path, step: Timed, seconds: u64) -> io::Result<()> {
        self.edit_timings(|file| {
            let times = (file.projects.entry(project.to_owned()).or_default())
                .entry(step)
                .or_default();
            times.push(seconds);
            let over = times.len().saturating_sub(KEPT);
            times.drain(..over);
        })
    }

    /// Lets go of the times of the project at `project`, as it's removed.
    pub(super) fn forget_timings(&mut self, project: &Path) -> io::Result<()> {
        if !self.timings.projects.contains_key(project) {
            return Ok(());
        }
        self.edit_timings(|file| {
            file.projects.remove(project);
        })
    }

    /// Changes the times as `edit` does, written first.
    fn edit_timings(&mut self, edit: impl FnOnce(&mut TimingsFile)) -> io::Result<()> {
        let mut timings = self.timings.clone();
        edit(&mut timings);
        kept::save(&self.dir.timings(), &timings)?;
        self.timings = timings;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use koyo_workspace_control::WorkspaceDir;

    use super::*;

    #[test]
    fn a_step_takes_the_middle_of_its_last_five_times_kept_across_runs_until_its_project_goes() {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("ws-timings")
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&root);
        let dir = WorkspaceDir::at(root.join("workspace"));
        fs::create_dir_all(dir.root()).unwrap();
        let project = Path::new("/data/workspace/repositories/monorepo.git");
        let mut store = Store::load(&dir).unwrap();
        store.add(project, None).unwrap();
        assert_eq!(store.takes(project, Timed::Install), None, "before it ran");
        for seconds in [900, 40, 60, 50, 70, 30] {
            store.took(project, Timed::Install, seconds).unwrap();
        }
        store.took(project, Timed::Trial, 12).unwrap();
        let again = Store::load(&dir).unwrap();
        let (install, trial) = (again.takes(project, Timed::Install), again.takes(project, Timed::Trial));
        let other = again.takes(Path::new("/src/other"), Timed::Install);
        let mut removed = again;
        removed.remove(project).unwrap();
        let forgotten = Store::load(&dir).unwrap().takes(project, Timed::Install);
        let _ = fs::remove_dir_all(&root);
        assert_eq!(install, Some(50), "900 let go of; the middle of 30, 40, 50, 60, 70");
        assert_eq!(trial, Some(12));
        assert_eq!(other, None, "another project's");
        assert_eq!(forgotten, None, "gone with its project");
    }
}
