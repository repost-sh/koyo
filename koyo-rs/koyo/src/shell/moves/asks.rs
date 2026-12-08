//! What moving a worktree would do, to each host at once, as the host the worktree is on answers
//! `moves.ask` (`docs/hosts.md` 4.2): asked off the main thread as the worktree's menu opens, and
//! again as the sheet opens on a worktree not asked of or a move tried again, each answer kept
//! until it's asked again. Two asks can cross: only the latest one's answer is kept.

use std::collections::HashMap;

use gpui_kit::{Context, SharedString, Task};
use koyo_workspace_control::Asked;

use crate::place::{HostId, WorktreeId};

/// A move: the worktree that moves, and the host it moves to.
pub(crate) type Move = (WorktreeId, HostId);

/// How asking of a move stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    Asking,
    Asked(Asked),
    /// The host couldn't be asked, and why.
    Unasked(SharedString),
}

/// What each worktree asked of last answered, by the worktree.
#[derive(Default)]
pub(crate) struct Asks {
    said: HashMap<WorktreeId, (u64, Said)>,
    asked: u64,
}

impl Asks {
    /// How asking of the moves of the worktree `of` stands, once it's asked.
    pub(crate) fn said(&self, of: &WorktreeId) -> Option<&Said> {
        self.said.get(of).map(|(_, said)| said)
    }

    /// Keeps what `asking` answers of the moves of the worktree `of`, once it has, unless it's
    /// asked again first.
    pub(crate) fn ask(
        &mut self,
        of: WorktreeId,
        asking: Task<Result<Asked, String>>,
        cx: &mut Context<Self>,
    ) {
        self.asked += 1;
        let number = self.asked;
        self.said.insert(of.clone(), (number, Said::Asking));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let said = match asking.await {
                Ok(asked) => Said::Asked(asked),
                Err(error) => Said::Unasked(error.into()),
            };
            this.update(cx, |this, cx| {
                if this.said.get(&of).is_some_and(|(asked, _)| *asked == number) {
                    this.said.insert(of, (number, said));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
