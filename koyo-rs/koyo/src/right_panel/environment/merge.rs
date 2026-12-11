//! What's saved merged into the project's default branch on this Mac (`docs/cloud.md` 4.2 step
//! 6): the branch New Worktree starts from unless the person picks another, as git names it here,
//! read each time the panel hears the environment's saved. Once a save the person pressed **Save**
//! for ends saved, the panel has the window ask over the window they pressed it in, once, whether
//! to merge it there (`shell::containers`); **Not now** leaves **Merge into main** in the panel
//! for later. **Merge** has git merge
//! `koyo/environment` into it here (`Repo::merge_branch`), by whom git commits as in the
//! project's checkout here, and the panel says it's merged and that pushing it is the person's,
//! or why git couldn't, changing nothing.

use std::path::Path;

use gpui_kit::Context;
use koyo_git::{Merged, Place, Ref, Repo};
use koyo_workspace_control::ENVIRONMENT_BRANCH;

use super::{EnvironmentEvent, EnvironmentPanel};
use crate::blocking::{self, Blocking};

impl EnvironmentPanel {
    /// It's saved: the branch it merges into read again, then, the first time a save **Save**
    /// was pressed for ends so, the window asked to ask whether to merge, over the window it was
    /// pressed in.
    pub(super) fn saved(&mut self, cx: &mut Context<Self>) {
        let Some(here) = self.place.here.clone() else {
            return;
        };
        let over = self.ask_over.take();
        let reading = blocking::spawn(cx.background_executor(), move |may| {
            default_branch(&here, may)
        });
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            let asked = this.update(cx, |this, cx| {
                cx.notify();
                match read {
                    Ok(into) => {
                        this.merge.into = Some(into.clone());
                        over.map(|over| (over, into))
                    }
                    Err(why) => {
                        this.failed(format!("Couldn't read the default branch: {why}"));
                        None
                    }
                }
            });
            if let Some((over, into)) = asked.ok().flatten() {
                (this.update(cx, |_, cx| cx.emit(EnvironmentEvent::AskToMerge { into, over }))).ok();
            }
        })
        .detach();
    }

    /// **Merge**: has git merge what's saved into the project's default branch here, saying it's
    /// merged once it is, or why git couldn't.
    pub(crate) fn merge(&mut self, cx: &mut Context<Self>) {
        let (Some(here), Some(into)) = (self.place.here.clone(), self.merge.into.clone()) else {
            return;
        };
        let branch = into.clone();
        let merging = blocking::spawn(cx.background_executor(), move |may| {
            merge_into(&here, &branch, may)
        });
        self.merge.merging = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let merged = merging.await;
            this.update(cx, |this, cx| {
                this.merge.merging = false;
                match merged {
                    Ok(_) => this.merge.merged = true,
                    Err(why) => this.failed(format!("Couldn't merge into {into}: {why}.")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The branch new worktrees of the project whose checkout here is `here` start from unless the
/// person picks another, as a branch here: `main` for `origin/main`.
fn default_branch(here: &Path, _: Blocking<'_>) -> Result<String, String> {
    let repo = Repo::open(&Place::Here, here).map_err(|error| error.message)?;
    let branches = repo.branches().map_err(|error| error.message)?;
    match repo.default_base(&branches) {
        Some(Ref::Local(branch) | Ref::Remote { branch, .. }) => Ok(branch),
        None => Err("git names no default branch here".to_owned()),
    }
}

/// Merges what's saved into `into` in the repository whose checkout here is `here`, by whom git
/// commits as there.
fn merge_into(here: &Path, into: &str, _: Blocking<'_>) -> Result<Merged, String> {
    let by = koyo_git::Signature::of(&Place::Here, here).map_err(|error| error.message)?;
    let repo = Repo::open(&Place::Here, here).map_err(|error| error.message)?;
    (repo.merge_branch(ENVIRONMENT_BRANCH, into, &by)).map_err(|error| error.message)
}
