//! A worktree's parked copies on the pool's other hosts (`docs/hosts.md` 6.5): the hosts that
//! hold one, as the worktree's record says, each move bringing the list along (`leave`), split
//! by whether they're online; and removed when the worktree is removed where it's current. The
//! host that removed it tells each host on the list (`RemoveParked`), which removes its
//! copy of that id, as removing a worktree does. The removal is kept in the store until each of
//! them was told, or left the pool, and while one is owed the service follows the gateway's
//! members, telling a host offline when the worktree went as it's back, and tells them again
//! after each wait [`AGAIN`] says, so a host whose service refused or failed is told again
//! whether or not the pool changes.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use koyo_daemon::backoff::Backoff;
use koyo_gateway_control::{self as gateway, DeviceId};
use koyo_workspace_control::{Code, Copies, Failure, Key, Session, WorktreeId};

use super::arrive::{Copy, copy_in};
use super::reach;
use crate::cloud::worktrees::in_containers;
use crate::record::{Record, State};
use crate::service::Service;
use crate::store::Removal;
use crate::wire;

/// The waits before the service reaches the gateway, or tells the removals owed, again: a
/// second, doubled each time up to a minute.
const AGAIN: Backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(60));

impl Service {
    /// Of a worktree removed on another host: removes this host's parked copy of it, whatever
    /// that loses, and its branch when `delete_branch`; nothing when it holds none. On a server
    /// the copy goes with its container (`back`). Refused while a move of it to here isn't
    /// settled.
    pub(crate) fn remove_parked(
        &self,
        key: &Key,
        worktree: &WorktreeId,
        delete_branch: bool,
    ) -> Result<(), Failure> {
        let _one = self.moves.arriving.lock();
        if self.unsettled_here(worktree) {
            return Err(Failure::new(
                Code::Refused,
                format!("A move of the worktree {worktree} to here isn't settled yet."),
            ));
        }
        if in_containers() {
            return self.remove_parked_container(key, worktree, delete_branch);
        }
        let Some(copy) = parked_copy(self, &self.repositories(key), worktree)? else {
            return Ok(());
        };
        let loss = copy.repo.inspect_removal(&copy.folder).map_err(wire::git)?;
        let removed = copy
            .repo
            .remove_worktree(&copy.folder, &loss, delete_branch);
        let place = self.places.of(&copy.folder);
        match removed {
            Err(error) if koyo_git::exists(&place, &copy.folder).map_err(wire::git)? => {
                return Err(wire::git(error));
            }
            Err(error) => log::info!(
                "{}'s branch stays: {}",
                copy.folder.display(),
                error.message
            ),
            Ok(()) => {}
        }
        copy.repo.unpark(&worktree.0).map_err(wire::git)
    }

    /// Which other hosts of the pool hold a parked copy of the worktree `worktree` of
    /// `project`, current here, as its record says: those online, and those offline. A host
    /// that left the pool is neither.
    pub(crate) fn worktree_copies(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<Copies, Failure> {
        let listed = self.checkout(project, worktree)?.worktree;
        let mut copies = Copies {
            parked: Vec::new(),
            owed: Vec::new(),
        };
        let holding = parked_hosts(self, &listed.path)?;
        if holding.is_empty() {
            return Ok(copies);
        }
        let members = reach::pool(&self.gateway)?;
        for (host, online) in reach::other_hosts(&members) {
            match (holding.contains(&host), online) {
                (true, true) => copies.parked.push(host),
                (true, false) => copies.owed.push(host),
                (false, _) => {}
            }
        }
        Ok(copies)
    }

    /// Owes the removal of the worktree `worktree` of the project known by `key`, with its
    /// branch when `delete_branch`, to the hosts `owed`, which hold a parked copy of it: kept,
    /// then told to each that can be reached now, and to the others as they can.
    pub(crate) fn owe_removal(
        self: &Arc<Self>,
        (key, worktree): (Key, WorktreeId),
        delete_branch: bool,
        owed: Vec<DeviceId>,
    ) {
        if owed.is_empty() {
            return;
        }
        let removal = Removal {
            key,
            worktree,
            delete_branch,
            owed,
        };
        if let Err(error) = self.store.lock().owe_removal(removal) {
            log::error!("couldn't keep a removal for the other hosts: {error}");
            return;
        }
        let service = Arc::clone(self);
        let telling =
            std::thread::Builder::new()
                .name("removals".into())
                .spawn(move || match reach::pool(&service.gateway) {
                    Ok(members) => service.tell_removals(&members),
                    Err(failure) => log::info!("{}", failure.message),
                });
        if let Err(error) = telling {
            log::error!("couldn't start telling the other hosts of a removal: {error}");
        }
        self.follow_removals();
    }

    /// While removals are owed, follows the gateway's members on a thread of its own and tells
    /// them again after a while on another, unless they do already.
    pub(crate) fn follow_removals(self: &Arc<Self>) {
        let service = Arc::clone(self);
        self.while_owed(&self.moves.following, "removals-pool", move || {
            service.following_pool();
        });
        let service = Arc::clone(self);
        self.while_owed(&self.moves.retrying, "removals-again", move || {
            service.telling_again();
        });
    }

    /// Runs `follow` on a thread called `name` unless `running` says one does, or no removal is
    /// owed; `running` says so from then until it says no removal is owed any more.
    fn while_owed(
        &self,
        running: &parking_lot::Mutex<bool>,
        name: &str,
        follow: impl FnOnce() + Send + 'static,
    ) {
        let mut running = running.lock();
        if *running || self.store.lock().removals().is_empty() {
            return;
        }
        match std::thread::Builder::new().name(name.into()).spawn(follow) {
            Ok(_) => *running = true,
            Err(error) => log::error!("couldn't follow the removals owed: {error}"),
        }
    }

    /// Tells the removals owed as each snapshot of the pool comes, the gateway reached again
    /// after each wait [`AGAIN`] says whenever the connection to it ends; until none is owed.
    fn following_pool(self: &Arc<Self>) {
        let mut backoff = AGAIN;
        loop {
            let watched = (gateway::connect(&self.gateway).map_err(|error| error.to_string()))
                .and_then(|gateway| gateway.follow().map_err(|failure| failure.to_string()));
            match watched {
                Ok(snapshots) => {
                    for snapshot in snapshots.map_while(Result::ok) {
                        backoff.reset();
                        self.tell_removals(&snapshot.members);
                        if self.none_owed(&self.moves.following) {
                            return;
                        }
                    }
                }
                Err(error) => log::info!("couldn't follow the pool for the removals owed: {error}"),
            }
            if self.none_owed(&self.moves.following) {
                return;
            }
            let _ = crossbeam_channel::after(backoff.next_wait()).recv();
        }
    }

    /// Tells the removals owed again after each wait [`AGAIN`] says, until none is owed: a host
    /// whose service refused or failed, its gateway up all along, is told again without the pool
    /// changing.
    fn telling_again(self: &Arc<Self>) {
        let mut backoff = AGAIN;
        loop {
            let _ = crossbeam_channel::after(backoff.next_wait()).recv();
            match reach::pool(&self.gateway) {
                Ok(members) => self.tell_removals(&members),
                Err(failure) => log::info!("{}", failure.message),
            }
            if self.none_owed(&self.moves.retrying) {
                return;
            }
        }
    }

    /// Whether no removal is owed any more, `running` then saying that no thread follows them.
    fn none_owed(&self, running: &parking_lot::Mutex<bool>) -> bool {
        let mut running = running.lock();
        let none = self.store.lock().removals().is_empty();
        if none {
            *running = false;
        }
        none
    }

    /// Tells each host among `members` that's online the removals owed to it, one host after
    /// the other, each over one session with it. A removal is owed no more to a host that took
    /// it, nor to one no longer in the pool, and is let go once it's owed to none.
    fn tell_removals(&self, members: &[gateway::local::Member]) {
        let _one = self.moves.telling.lock();
        let peers: HashMap<DeviceId, Option<Session>> = reach::other_hosts(members)
            .map(|(host, online)| {
                (host, online.then(|| reach::peer(&self.gateway, host, &self.release)))
            })
            .collect();
        let removals = self.store.lock().removals().to_vec();
        for removal in removals {
            let mut done = Vec::new();
            for &host in &removal.owed {
                let peer = match peers.get(&host) {
                    None => {
                        done.push(host);
                        continue;
                    }
                    Some(None) => continue,
                    Some(Some(peer)) => peer,
                };
                let removed = peer.client().and_then(|client| {
                    client.remove_parked(&removal.key, &removal.worktree, removal.delete_branch)
                });
                match removed {
                    Ok(()) => done.push(host),
                    Err(error) => log::info!("{host} wasn't told of a removal yet: {error}"),
                }
            }
            if done.is_empty() {
                continue;
            }
            if let Err(error) = self.store.lock().owed_no_more(&removal.worktree, &done) {
                log::warn!("couldn't keep that a removal was told: {error}");
            }
        }
    }
}

/// The other hosts that hold a parked copy of the worktree whose checkout is at `folder`, as
/// its record, which `service` reads, says.
pub(crate) fn parked_hosts(service: &Service, folder: &Path) -> Result<Vec<DeviceId>, Failure> {
    let place = service.places.of(folder);
    let git_dir = koyo_git::git_dir(&place, folder).map_err(wire::git)?;
    let record = (service.records.existing(&place, &git_dir))
        .map_err(|error| crate::service::unkept(folder, &error))?;
    Ok(record.map(|record| record.parked).unwrap_or_default())
}

/// The parked copy of `worktree` among the checkouts `listed`, if there's one, as `service`
/// reads its records.
fn parked_copy(
    service: &Service,
    listed: &[(koyo_git::Repo, Vec<koyo_git::Worktree>)],
    worktree: &WorktreeId,
) -> Result<Option<Copy>, Failure> {
    Ok(copy_in(service, listed, worktree)?.filter(|copy| {
        matches!(
            copy.record,
            Record {
                state: State::Parked { .. },
                ..
            }
        )
    }))
}
