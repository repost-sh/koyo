//! A worktree's parked copies on the pool's other hosts (`docs/hosts.md` 6.5): the hosts that
//! hold one, as the worktree's record says, each move bringing the list along (`leave`), split
//! by whether they're online; and removed when the worktree is removed where it's current. The
//! host that removed it tells each host on the list (`moves.removeParked`), which removes its
//! copy of that id, as removing a worktree does. The removal is kept in the store until each of
//! them was told, or left the pool, and while one is owed the service follows the gateway's
//! members, telling a host offline when the worktree went as it's back, and tells them again
//! after a while, the wait doubling up to [`AGAIN_AT_MOST`], so a host whose service refused or
//! failed is told again whether or not the pool changes.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use koyo_gateway_control::{self as gateway, DeviceId, GatewayDir};
use koyo_workspace_control::{Code, Copies, Failure, Key, WorktreeId};

use super::arrive::{Copy, copy_in};
use super::reach;
use crate::record::{self, Record, State};
use crate::service::Service;
use crate::store::Removal;
use crate::wire;

/// The longest the service waits before reaching the gateway, or telling the removals owed,
/// again.
const AGAIN_AT_MOST: Duration = Duration::from_secs(60);

impl Service {
    /// Of a worktree removed on another host: removes this host's parked copy of it, whatever
    /// that loses, and its branch when `delete_branch`; nothing when it holds none. Refused
    /// while a move of it to here isn't settled.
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
        let Some(copy) = parked_copy(&self.repositories(key), worktree)? else {
            return Ok(());
        };
        let loss = copy.repo.inspect_removal(&copy.folder).map_err(wire::git)?;
        let removed = copy
            .repo
            .remove_worktree(&copy.folder, &loss, delete_branch);
        match removed {
            Err(error) if copy.folder.exists() => return Err(wire::git(error)),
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
        let (_, listed) = self.listed_worktree(project, worktree)?;
        let mut copies = Copies {
            parked: Vec::new(),
            owed: Vec::new(),
        };
        let holding = parked_hosts(&listed.path)?;
        if holding.is_empty() {
            return Ok(copies);
        }
        let members = pool(&self.gateway)?;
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
                .spawn(move || match pool(&service.gateway) {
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
    /// after a wait twice as long as the one before, up to [`AGAIN_AT_MOST`], whenever the
    /// connection to it ends; until none is owed.
    fn following_pool(self: &Arc<Self>) {
        let mut wait = Duration::from_secs(1);
        loop {
            let watched = gateway::Client::connect(&self.gateway).and_then(gateway::Client::watch);
            match watched {
                Ok(snapshots) => {
                    for snapshot in snapshots.map_while(Result::ok) {
                        wait = Duration::from_secs(1);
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
            let _ = crossbeam_channel::after(wait).recv();
            wait = (wait * 2).min(AGAIN_AT_MOST);
        }
    }

    /// Tells the removals owed again after a wait twice as long as the one before, up to
    /// [`AGAIN_AT_MOST`], until none is owed: a host whose service refused or failed, its
    /// gateway up all along, is told again without the pool changing.
    fn telling_again(self: &Arc<Self>) {
        let mut wait = Duration::from_secs(1);
        loop {
            let _ = crossbeam_channel::after(wait).recv();
            match pool(&self.gateway) {
                Ok(members) => self.tell_removals(&members),
                Err(failure) => log::info!("{}", failure.message),
            }
            if self.none_owed(&self.moves.retrying) {
                return;
            }
            wait = (wait * 2).min(AGAIN_AT_MOST);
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
    /// the other. A removal is owed no more to a host that took it, nor to one no longer in the
    /// pool, and is let go once it's owed to none.
    fn tell_removals(&self, members: &[gateway::Member]) {
        let _one = self.moves.telling.lock();
        let hosts: Vec<(DeviceId, bool)> = reach::other_hosts(members).collect();
        let removals = self.store.lock().removals().to_vec();
        for removal in removals {
            let mut done = Vec::new();
            for &host in &removal.owed {
                match hosts.iter().find(|(member, _)| *member == host) {
                    None => done.push(host),
                    Some((_, false)) => {}
                    Some((_, true)) => {
                        let client = reach::client(&self.gateway, host, &self.release);
                        let removed = client.remove_parked(
                            &removal.key,
                            &removal.worktree,
                            removal.delete_branch,
                        );
                        match removed {
                            Ok(()) => done.push(host),
                            Err(error) => {
                                log::info!("{host} wasn't told of a removal yet: {error}");
                            }
                        }
                    }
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
/// its record says.
pub(crate) fn parked_hosts(folder: &Path) -> Result<Vec<DeviceId>, Failure> {
    let git_dir = koyo_git::git_dir(folder).map_err(wire::git)?;
    let record =
        record::existing(&git_dir).map_err(|error| crate::service::unkept(folder, &error))?;
    Ok(record.map(|record| record.parked).unwrap_or_default())
}

/// The parked copy of `worktree` among the checkouts `listed`, if there's one.
fn parked_copy(
    listed: &[(koyo_git::Repo, Vec<koyo_git::Worktree>)],
    worktree: &WorktreeId,
) -> Result<Option<Copy>, Failure> {
    Ok(copy_in(listed, worktree)?.filter(|copy| {
        matches!(
            copy.record,
            Record {
                state: State::Parked { .. },
                ..
            }
        )
    }))
}

/// The pool's members, as the gateway in `dir` lists them.
fn pool(dir: &GatewayDir) -> Result<Vec<gateway::Member>, Failure> {
    let members = gateway::Client::connect(dir).and_then(|mut gateway| gateway.pool());
    members
        .map_err(|error| Failure::new(Code::Internal, format!("Couldn't read the pool: {error}")))
}
