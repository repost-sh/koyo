//! What a move of a worktree to each host would do, as the host the worktree is on answers
//! `moves.ask` (`docs/hosts.md` 4.2): asked off the main thread as the worktree's menu opens, and
//! again as the sheet opens on a move not asked of or tried again, each answer kept until it's
//! asked again. Two asks can cross: only the latest one's answer is kept.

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

/// What each move asked of last answered, by the move.
#[derive(Default)]
pub(crate) struct Asks {
    said: HashMap<Move, (u64, Said)>,
    asked: u64,
}

impl Asks {
    /// How asking of the move `of` stands, once it's asked.
    pub(crate) fn said(&self, of: &Move) -> Option<&Said> {
        self.said.get(of).map(|(_, said)| said)
    }

    /// Keeps what `asking` answers of the move `of`, once it has, unless it's asked again first.
    pub(crate) fn ask(
        &mut self,
        of: Move,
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
