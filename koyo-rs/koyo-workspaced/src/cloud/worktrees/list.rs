//! A project's worktrees in containers, as `worktrees.list` says them (`docs/cloud.md` 3.2): those
//! being made, as their making stands, with the branch each is to check out; then each container
//! in Incus's project `koyo` its project's key names, made, with its record's id and moves, and its
//! head, both read in the container through Incus, its path its checkout's in the work folder.

use std::io;
use std::path::Path;

use koyo_incus::{Cause, IncusError, Instance};
use koyo_workspace_control::{ContainerState, Head, Key, Worktree};

use super::{PROJECT_KEY, key_value};
use crate::cloud::exec::container;
use crate::cloud::prepare::WORKTREES;
use crate::service::Service;

impl Service {
    /// The worktrees in containers of the project at `project`, known by `key`.
    pub(crate) fn containers_of(&self, project: &Path, key: &Key) -> Vec<Worktree> {
        let makings: Vec<_> = (self.store.lock().makings().iter())
            .filter(|making| making.project == project)
            .cloned()
            .collect();
        let mut listed: Vec<Worktree> = makings.iter().map(|making| self.making_listed(making)).collect();
        let instances = match self.cloud.client(WORKTREES).instances() {
            Ok(instances) => instances,
            Err(error) => {
                if !no_incus(&error) {
                    log::warn!("couldn't list {}'s containers: {error}", project.display());
                }
                return listed;
            }
        };
        let value = key_value(key);
        let made = (instances.into_iter())
            .filter(|instance| instance.config.get(PROJECT_KEY) == Some(&value))
            .filter(|instance| !makings.iter().any(|making| making.name == instance.name));
        for instance in made {
            match self.made_listed(&instance) {
                Ok(Some(worktree)) => listed.push(worktree),
                Ok(None) => {}
                Err(error) => log::warn!("couldn't read the container {}: {error}", instance.name),
            }
        }
        listed
    }

    /// The worktree the container `instance` holds, made, as its record and its head say; none
    /// when it has no record.
    fn made_listed(&self, instance: &Instance) -> io::Result<Option<Worktree>> {
        let layout = &self.cloud.layout;
        let container = container(&self.cloud.client(WORKTREES), layout, &instance.name)
            .map_err(io::Error::other)?;
        let git_dir = format!("{}/worktrees/{}", layout.repository(), instance.name);
        let place = koyo_place::Place::Container(container.clone());
        let Some(record) = self.records.existing(&place, Path::new(&git_dir))? else {
            return Ok(None);
        };
        let head = (container.read(&format!("{git_dir}/HEAD")))
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other(format!("{git_dir} has no HEAD")))?;
        let head = String::from_utf8_lossy(&head);
        let head = match head.trim().strip_prefix("ref: refs/heads/") {
            Some(branch) => Head::Branch(branch.to_owned()),
            None => Head::Detached(head.trim().to_owned()),
        };
        Ok(Some(Worktree {
            moving: self.moves.moving(&record.id),
            id: record.id,
            path: Path::new(&layout.work).join(&instance.name),
            head,
            main: false,
            moves: record.moves,
            container: Some(ContainerState::Running),
        }))
    }
}

/// Whether `error` says Incus isn't on the host at all: nothing at its socket, or nothing
/// listening there.
fn no_incus(error: &IncusError) -> bool {
    matches!(
        &error.cause,
        Cause::Connection {
            kind: io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused,
            ..
        }
    )
}
