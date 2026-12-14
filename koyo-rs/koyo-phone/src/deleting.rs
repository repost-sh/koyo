//! Deleting a worktree, as the Mac's Delete does (`docs/hosts.md` 6.5): its host first says what
//! deleting would lose, what runs in it and the copies parked on the pool's other hosts that go
//! too, and whether its branch goes along unless the person says otherwise ([`inspect`]); then
//! the host deletes it as long as that loses no more than what the person was shown, checking
//! again just before, and stops what runs in it first ([`delete`]). The sentences are the Mac's
//! own (`koyo_workspace_api::words::deleting`). Deleted or not, the pool's list shows the
//! project's worktrees as the host lists them then.

use std::path::Path;
use std::sync::Arc;

use koyo_gateway_wire::DeviceId;
use koyo_workspace_api::words::{Named, Naming, deleting};
use koyo_workspace_api::{ClientError, Code, Copies, Inspected, Loss, WorktreeId};
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::lists;
use crate::shared::Shared;

/// What deleting a worktree would do, as its host said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deleting {
    /// What deleting loses, which deleting is held to: handed back as it is to delete it.
    pub loss: Loss,
    /// Whether its branch goes along unless the person says otherwise: only when nothing goes
    /// with it.
    pub delete_branch: bool,
    pub said: Said,
}

/// What deleting a worktree loses and does, in the Mac's words, in the order its Delete says
/// them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// "Nothing uncommitted is lost.", or "3 uncommitted changes are lost".
    pub changes: String,
    /// The changed files named under it, a few at most.
    pub files: Vec<String>,
    /// What sums up the changed files not named: "and 4 more".
    pub more: Option<String>,
    /// "1 commit on no branch is lost", for a worktree with no branch checked out.
    pub commits: Option<String>,
    /// "Ignored files go too: target, .env and 2 more".
    pub ignored: Option<String>,
    /// "Its terminal stops: server (running, command running)".
    pub terminals: Option<String>,
    /// "Its copy on mini goes too.", "studio is offline. Its copy goes when it's back."
    pub copies: Vec<String>,
    /// **Delete branch**, the toggle that takes the worktree's branch along, when it has one
    /// checked out: none for a detached one.
    pub branch: Option<BranchNote>,
}

/// The branch **Delete branch** takes along, and what's said under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchNote {
    /// The branch, by its name.
    pub name: String,
    /// "Every commit on it is on another branch too.", "It was here before the worktree.", "Its
    /// last commit is on no other branch.", "3 of its commits are on no other branch."
    pub note: String,
    /// Whether the note warns: some of its commits are on no other branch.
    pub warns: bool,
}

/// What deleting the worktree `worktree` of `project`, the main checkout on `host`, would do, as
/// `host` says it.
pub fn inspect(
    shared: &Arc<Shared>,
    host: DeviceId,
    project: &Path,
    worktree: &WorktreeId,
) -> Result<Deleting, PhoneError> {
    let client = shared.workspace(host)?;
    let (inspected, copies) = std::thread::scope(|scope| {
        let copying = scope.spawn(|| client.worktree_copies(project, worktree));
        let inspected = client.inspect_worktree(project, worktree);
        let copies = copying.join().unwrap_or(Err(ClientError::Closed));
        (inspected, copies)
    });
    let inspected = shared.answer(host, inspected)?;
    let copies = shared.answer(host, copies)?;
    Ok(said_of(inspected, &copies, |device| shared.named(device)))
}

/// What deleting a worktree would do, as its host said it was `inspected` and its copies are
/// `copies`, each host as `named` names it.
fn said_of(inspected: Inspected, copies: &Copies, named: impl Fn(&DeviceId) -> Named) -> Deleting {
    let loss = inspected.loss;
    let said = Said {
        changes: deleting::changes(&loss),
        files: deleting::listed_changes(&loss).to_vec(),
        more: deleting::unlisted_changes(&loss),
        commits: deleting::commits(&loss),
        ignored: deleting::ignored(&loss),
        terminals: deleting::terminals(&inspected.terminals),
        copies: deleting::copies(copies, named),
        branch: loss.head.branch().map(|name| {
            let (note, warns) = deleting::branch_note(&loss);
            BranchNote {
                name: name.to_owned(),
                note,
                warns,
            }
        }),
    };
    Deleting {
        delete_branch: deleting::deletes_branch(&loss),
        loss,
        said,
    }
}

/// Has `host` delete the worktree `worktree` of `project`, its main checkout there, as long as
/// that loses no more than `loss`, what [`inspect`] said, and its branch with it when
/// `delete_branch`: why its branch stayed, when it was to go and couldn't. A worktree that's
/// moving is refused in the Mac's words, the move cancelled or ended first.
pub fn delete(
    shared: &Arc<Shared>,
    (host, project): (DeviceId, &Path),
    worktree: &WorktreeId,
    loss: Loss,
    delete_branch: bool,
) -> Result<Option<String>, PhoneError> {
    let client = shared.workspace(host)?;
    let removed = client.remove_worktree(project, worktree, loss, delete_branch);
    let removed = removed.map_err(|error| match error {
        ClientError::Failed(mut failure) if failure.code == Code::Moving => {
            if let Some(said) = unremovable(shared, (host, project), worktree) {
                failure.message = said;
            }
            ClientError::Failed(failure)
        }
        error => error,
    });
    shared.answer(host, removed).map(|removed| removed.branch_kept)
}

/// Why the worktree `worktree` of `project` on `host` can't be deleted while it moves, as the
/// pool's list last showed it moving.
fn unremovable(
    shared: &Shared,
    (host, project): (DeviceId, &Path),
    worktree: &WorktreeId,
) -> Option<String> {
    let listed = lists::worktree(shared, host, project, worktree)?;
    let moving = listed.moving?;
    let naming = Naming {
        branch: listed.head.branch().unwrap_or_default().to_owned(),
        from: shared.named(&host),
        to: shared.named(&moving.to),
        to_device: Some(moving.to),
    };
    moving.state.unremovable(&naming)
}

#[cfg(test)]
mod tests;
