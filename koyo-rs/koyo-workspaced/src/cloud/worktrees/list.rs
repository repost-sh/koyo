//! A project's worktrees in containers, as `worktrees.list` says them (`docs/cloud.md` 3.2): those
//! being made, as their making stands, with the branch each is to check out; then each container
//! in Incus's project `koyo` its project's key names, made, with the worktree's id the server
//! keeps of it in Incus, its record's moves and its head, both read in the container through
//! Incus, its path its checkout's in the work folder,
//! and how its keeper finds it (`keeper`): running, starting, or failed to start. A container
//! whose record says its worktree is parked is listed by no client (`docs/hosts.md` 3.2), nor one
//! a move is bringing here, whose record says so until the move turns over.

use std::io;
use std::path::Path;

use koyo_incus::{Cause, IncusError, Instance};
use koyo_place::{Container, Layout};
use koyo_workspace_control::{Head, Key, Worktree, WorktreeId};

use super::{PROJECT_KEY, WORKTREE_ID, key_value};
use crate::cloud::exec::container;
use crate::cloud::prepare::WORKTREES;
use crate::record::State;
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

    /// The worktree the container `instance` holds, made and current, as its record and its head
    /// say; none when it has no record, or one that says it's parked. Which worktree it is, its
    /// id, is what the server keeps of it in Incus ([`WORKTREE_ID`]), never what its record in
    /// the container says, which the container's own code may write.
    pub(super) fn made_listed(&self, instance: &Instance) -> io::Result<Option<Worktree>> {
        let id = (instance.config.get(WORKTREE_ID)).ok_or_else(|| {
            io::Error::other(format!("the container {} keeps no worktree", instance.name))
        })?;
        let layout = &self.cloud.layout;
        let container = container(&self.cloud.client(WORKTREES), layout, &instance.name)
            .map_err(io::Error::other)?;
        let git_dir = format!("{}/worktrees/{}", layout.repository(), instance.name);
        let place = koyo_place::Place::Container(container.clone());
        let record = self.records.existing(&place, Path::new(&git_dir))?;
        let Some(record) = record.filter(|record| record.state == State::Current) else {
            return Ok(None);
        };
        let id = WorktreeId(id.clone());
        Ok(Some(Worktree {
            moving: self.moves.moving(&id),
            id,
            path: Path::new(&layout.work).join(&instance.name),
            head: head_in(&container, layout)?,
            main: false,
            moves: record.moves,
            container: Some(self.cloud.keepers.said(&instance.name)),
        }))
    }
}

/// What the checkout in `container`, laid out as `layout` says, has checked out now, as its
/// `HEAD` in the container's repository says.
pub fn head_in(container: &Container, layout: &Layout) -> io::Result<Head> {
    let git_dir = format!("{}/worktrees/{}", layout.repository(), container.name());
    let head = (container.read(&format!("{git_dir}/HEAD")))
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::other(format!("{git_dir} has no HEAD")))?;
    let head = String::from_utf8_lossy(&head);
    Ok(match head.trim().strip_prefix("ref: refs/heads/") {
        Some(branch) => Head::Branch(branch.to_owned()),
        None => Head::Detached(head.trim().to_owned()),
    })
}

/// Whether `error` says Incus isn't on the host at all: nothing at its socket, or nothing
/// listening there.
pub(super) fn no_incus(error: &IncusError) -> bool {
    matches!(
        &error.cause,
        Cause::Connection {
            kind: io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused,
            ..
        }
    )
}
