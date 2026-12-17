//! Following a worktree's checkout (`FollowCheckout`): what it has changed since its last commit,
//! how its branch stands against where it's published, and its pull request. Each checkout
//! followed is opened once, however many follow it, and kept with two tasks on gRPC's runtime,
//! whose reads each run where they may block. One keeps the changes (`koyo_checkout::Kept`), read
//! as the follow begins, then again as the checkout's project says what was written. The other
//! keeps how the branch stands (`koyo_checkout::Known`), a round of reading it begun each time the
//! last is old, and on another branch, where nothing known of the last one holds. Each state that differs from the last is sent to every follower, the first as soon as the
//! changes are read. The tasks end, and the project with them, when the last follower lets go, or
//! the project is removed.
//!
//! A worktree in a container has its checkout there, which git is opened on from here no more than
//! the app opens another host's: its followers are told there's none, as they are while a checkout
//! can't be read, as once it's removed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::StreamExt as _;
use koyo_checkout::{GOOD_FOR, Kept, Known, Moved, Opened, Step, touched};
use koyo_git::Checkout as Git;
use koyo_project::{Feed, Options, Project};
use koyo_rpc::call::blocking;
use koyo_workspace_control::{Checkout, CheckoutNow, Code, Failure, WorktreeId};
use parking_lot::Mutex;
use tokio::task::{AbortHandle, JoinSet};

use crate::follow::Follower;
use crate::service::Service;

/// The checkouts followed, each by its worktree's id.
#[derive(Default)]
pub struct CheckoutFollows {
    followed: Mutex<HashMap<WorktreeId, Followed>>,
}

/// A checkout followed.
struct Followed {
    project: PathBuf,
    told: Arc<Told>,
    /// What keeps it read; none for one that isn't among the host's own files.
    reading: Option<AbortHandle>,
}

impl Drop for Followed {
    fn drop(&mut self) {
        if let Some(reading) = &self.reading {
            reading.abort();
        }
    }
}

/// What a checkout's followers are told.
#[derive(Default)]
struct Told(Mutex<Telling>);

#[derive(Default)]
struct Telling {
    followers: Vec<Follower<CheckoutNow>>,
    changes: Changes,
    known: Known,
    last: Option<CheckoutNow>,
}

/// What's read of a checkout's changes.
#[derive(Clone, Copy, Debug, Default)]
enum Changes {
    /// Nothing yet.
    #[default]
    Unread,
    /// They can't be: there's no checkout, or git can't say.
    Unreadable,
    Read {
        files: u32,
        added: u32,
        removed: u32,
    },
}

impl Told {
    /// Tells `follower` what its followers were told last, if anything was, and each state after.
    fn join(&self, follower: Follower<CheckoutNow>) {
        let mut telling = self.0.lock();
        if let Some(last) = telling.last.clone() {
            follower.send(last);
        }
        telling.followers.push(follower);
    }

    /// Takes in what `change` does, and tells every follower when the checkout then differs from
    /// what they were told last; one no longer following is let go.
    fn change<T>(&self, change: impl FnOnce(&mut Telling) -> T) -> T {
        let mut telling = self.0.lock();
        let changed = change(&mut telling);
        let now = telling.now().filter(|now| telling.last.as_ref() != Some(now));
        if let Some(now) = now {
            telling.followers.retain(|follower| follower.send(now.clone()));
            telling.last = Some(now);
        }
        changed
    }

    /// Its changes are `changes` now.
    fn changes(&self, changes: Changes) {
        self.change(|telling| telling.changes = changes);
    }

    /// Whether any follow it still, once the follower `id` doesn't.
    fn forget(&self, id: u64) -> bool {
        let mut telling = self.0.lock();
        telling.followers.retain(|known| known.id != id);
        !telling.followers.is_empty()
    }
}

impl Telling {
    /// The checkout as it's told; nothing until its changes were first read.
    fn now(&self) -> Option<CheckoutNow> {
        match self.changes {
            Changes::Unread => None,
            Changes::Unreadable => Some(CheckoutNow(None)),
            Changes::Read {
                files,
                added,
                removed,
            } => Some(CheckoutNow(Some(Checkout {
                files,
                added,
                removed,
                standing: self.known.standing().cloned(),
            }))),
        }
    }
}

impl CheckoutFollows {
    /// Ends the follow of the follower `id`, whose stream was let go.
    pub fn forget(&self, id: u64) {
        self.followed.lock().retain(|_, followed| followed.told.forget(id));
    }

    /// Ends every follow of a checkout of `project`.
    pub fn end_project(&self, project: &Path) {
        self.followed.lock().retain(|_, followed| followed.project != project);
    }
}

impl Service {
    /// Follows the checkout of the worktree `worktree` of `project` for `joining`, who hears it as
    /// soon as it's read, what was told last first when the follow was under way.
    pub(crate) fn follow_checkout(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        joining: Follower<CheckoutNow>,
    ) -> Result<(), Failure> {
        let path = match self.listed_worktree(project, worktree) {
            Ok((_, listed)) => Some(listed.path),
            Err(failure) if failure.code == Code::NotFound => {
                self.in_container(project, worktree)?.ok_or(failure)?;
                None
            }
            Err(failure) => return Err(failure),
        };
        let runtime = koyo_rpc::runtime().map_err(|error| {
            Failure::new(Code::Internal, format!("Couldn't follow the checkout: {error}"))
        })?;
        let mut followed = self.follows.checkouts.followed.lock();
        if let Some(followed) = followed.get(worktree) {
            followed.told.join(joining);
            return Ok(());
        }
        let told = Arc::new(Told::default());
        told.join(joining);
        let reading = if let Some(path) = path {
            Some(runtime.spawn(keep(path, Arc::clone(&told))).abort_handle())
        } else {
            told.changes(Changes::Unreadable);
            None
        };
        followed.insert(
            worktree.clone(),
            Followed {
                project: project.to_owned(),
                told,
                reading,
            },
        );
        Ok(())
    }
}

/// Keeps the checkout at `path` read, telling `told`, until it's let go.
async fn keep(path: PathBuf, told: Arc<Told>) {
    let at = path.clone();
    let opened = match blocking(move || koyo_checkout::open(&path)).await {
        Ok(Ok(opened)) => opened,
        Ok(Err(error)) => {
            log::warn!("couldn't open the checkout at {}: {error}", at.display());
            return told.changes(Changes::Unreadable);
        }
        Err(_stopped) => return told.changes(Changes::Unreadable),
    };
    let Opened {
        git,
        dirs,
        root,
        head,
    } = opened;
    let mut written =
        Project::open(Options::new(root.path().to_owned(), Some(dirs))).subscribe(Feed::Written);
    log::info!("following the changes in {}", at.display());
    let mut kept = Kept::new(git, head);
    let mut standing = JoinSet::new();
    standing.spawn(stand(Arc::clone(kept.git()), Arc::clone(&told)));
    read(&mut kept, &told).await;
    while let Some(update) = written.next().await {
        if let Some(why) = &update.unwatched {
            kept.unwatched(why);
        }
        let moved = if kept.touched(touched(&update)) {
            read_head(&mut kept).await
        } else {
            None
        };
        if moved == Some(Moved::Branch) {
            standing.shutdown().await;
            told.change(|telling| telling.known = Known::default());
            standing.spawn(stand(Arc::clone(kept.git()), Arc::clone(&told)));
        }
        read(&mut kept, &told).await;
        if moved == Some(Moved::Commit) {
            take(kept.git(), &told, Step::committed()).await;
        }
    }
}

/// Reads where `HEAD` is: where it moved to, if it did.
async fn read_head(kept: &mut Kept) -> Option<Moved> {
    let git = Arc::clone(kept.git());
    let head = blocking(move || git.head().ok()).await.ok()?;
    kept.head_at(head)
}

/// Reads what's stale of `kept`'s changes, if anything is, and tells `told` them.
async fn read(kept: &mut Kept, told: &Told) {
    let Some(reading) = kept.begin() else {
        return;
    };
    let Ok(read) = blocking(move || reading.run()).await else {
        return told.changes(Changes::Unreadable);
    };
    kept.took(read);
    let (added, removed) = kept.totals();
    told.changes(if kept.reads() {
        Changes::Read {
            files: u32::try_from(kept.files().len()).unwrap_or(u32::MAX),
            added,
            removed,
        }
    } else {
        Changes::Unreadable
    });
}

/// Keeps how the branch of `git` stands read, telling `told`, until it's let go.
async fn stand(git: Arc<Git>, told: Arc<Told>) {
    loop {
        take(&git, &told, Step::round()).await;
        tokio::time::sleep(GOOD_FOR).await;
    }
}

/// Takes `step` of reading the branch of `git`, and those after it, telling `told` what each
/// finds.
async fn take(git: &Arc<Git>, told: &Told, step: Step) {
    let mut next = Some(step);
    while let Some(step) = next {
        let git = Arc::clone(git);
        let Ok(found) = blocking(move || step.run(&git)).await else {
            return;
        };
        next = told.change(|telling| telling.known.take(found));
    }
}
