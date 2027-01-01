//! What goes on in a chat, as a tab, a checkout, a project or a space says it of the chats in it
//! (`docs/activity.md`): the work, and what it has for the person, two things that are each said
//! whatever the other is. Both are put together one way, so nothing the app or the phone reads
//! off a row is worked out anywhere but here.

use std::iter::Sum;
use std::ops::Add;

use serde::{Deserialize, Serialize};

use crate::cli::{CliChatState, CliChatSummary};
use crate::model::{Status, ThreadSummary};
use crate::work::Work;

/// What a chat has for the person, least urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Attention {
    /// It finished, and they haven't looked since.
    Unread,
    /// It failed, and they haven't looked since.
    Failed,
    /// It waits for them.
    NeedsYou,
}

impl Attention {
    fn of(summary: &ThreadSummary) -> Option<Self> {
        if summary.needs.is_some() {
            return Some(Attention::NeedsYou);
        }
        let ended = if summary.status == Status::Failed {
            Attention::Failed
        } else {
            Attention::Unread
        };
        summary.unread.then_some(ended)
    }
}

/// What goes on in a chat, or in several put together: all their work, and the most urgent of what
/// they have for the person.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    pub work: Work,
    pub attention: Option<Attention>,
}

impl Activity {
    pub fn of(summary: &ThreadSummary) -> Self {
        Activity {
            work: summary.work(),
            attention: Attention::of(summary),
        }
    }

    /// What goes on in a chat as its checkout's row says it. Of one a person closed, in no tab,
    /// there's less to say: it has nothing new to tell until it's opened, but its work goes on,
    /// and it may wait for them.
    pub fn in_checkout(summary: &ThreadSummary) -> Self {
        let activity = Activity::of(summary);
        let said = |attention: &Attention| summary.tab_open || *attention == Attention::NeedsYou;
        Activity {
            attention: activity.attention.filter(said),
            ..activity
        }
    }

    /// What goes on in a chat that runs in its provider's own CLI, as the CLI last said: a
    /// turn at work and what runs beside it, or the CLI waiting on the person.
    pub fn of_cli(summary: &CliChatSummary) -> Self {
        let waits = summary.state == CliChatState::NeedsYou;
        Activity {
            work: summary.work(),
            attention: waits.then_some(Attention::NeedsYou),
        }
    }

    /// This, with something that waits for the person too if `waits`, as a terminal does.
    #[must_use]
    pub fn with_waiting(self, waits: bool) -> Self {
        let waiting = waits.then_some(Attention::NeedsYou);
        Activity {
            attention: self.attention.max(waiting),
            ..self
        }
    }
}

impl Add for Activity {
    type Output = Activity;

    fn add(self, other: Activity) -> Activity {
        Activity {
            work: self.work + other.work,
            attention: self.attention.max(other.attention),
        }
    }
}

impl Sum for Activity {
    fn sum<I: Iterator<Item = Activity>>(activities: I) -> Activity {
        activities.fold(Activity::default(), Add::add)
    }
}

#[cfg(test)]
mod tests {
    use super::{Activity, Attention};
    use crate::ids::{ThreadId, Time};
    use crate::model::{Beside, Status, ThreadSummary};
    use crate::requests::RequestKind;
    use crate::work::Work;

    fn chat(status: Status, needs: Option<RequestKind>, unread: bool) -> ThreadSummary {
        ThreadSummary {
            id: ThreadId("0001".into()),
            cwd: "/work".into(),
            title: "A chat".into(),
            provider: "claude".into(),
            model: None,
            effort: None,
            fast: false,
            permission: None,
            plan: false,
            context_window: None,
            brief: None,
            status,
            needs,
            beside: Beside::default(),
            queued: 0,
            unread,
            tab_open: true,
            updated_at: Time("2026-12-09T10:00:00.000Z".into()),
            said: None,
        }
    }

    fn says(chat: &ThreadSummary) -> (bool, Option<Attention>) {
        let activity = Activity::of(chat);
        (activity.work.turn, activity.attention)
    }

    #[test]
    fn a_chat_says_its_turn_and_what_it_has_for_the_person() {
        use Attention::{Failed, NeedsYou, Unread};
        use Status::{Idle, Working};

        assert_eq!(says(&chat(Idle, None, false)), (false, None));
        assert_eq!(says(&chat(Working, None, false)), (true, None));
        assert_eq!(says(&chat(Idle, None, true)), (false, Some(Unread)));
        assert_eq!(
            says(&chat(Working, None, true)),
            (true, Some(Unread)),
            "neither hides the other"
        );
        assert_eq!(says(&chat(Status::Failed, None, true)), (false, Some(Failed)));
        assert_eq!(says(&chat(Status::Failed, None, false)), (false, None), "seen");
        assert_eq!(
            says(&chat(Working, Some(RequestKind::Approval), true)),
            (false, Some(NeedsYou)),
            "a turn that waits for the person isn't at work"
        );
    }

    #[test]
    fn what_runs_beside_a_turn_is_work_whatever_the_chat_asks() {
        let beside = Beside {
            subagents: 3,
            tasks: 1,
        };
        let asking = ThreadSummary {
            beside,
            ..chat(Status::Working, Some(RequestKind::Question), false)
        };
        let activity = Activity::of(&asking);
        assert_eq!(activity.work, Work { turn: false, beside });
        assert_eq!(activity.attention, Some(Attention::NeedsYou));
    }

    #[test]
    fn a_chat_in_no_tab_says_its_checkout_its_work_and_that_it_waits_but_nothing_new() {
        let closed = |chat| ThreadSummary {
            tab_open: false,
            ..chat
        };
        let news = chat(Status::Working, None, true);
        assert_eq!(Activity::in_checkout(&news), Activity::of(&news));
        let said = Activity::in_checkout(&closed(news));
        assert_eq!((said.work.turn, said.attention), (true, None));
        let asks = closed(chat(Status::Working, Some(RequestKind::Plan), true));
        assert_eq!(Activity::in_checkout(&asks).attention, Some(Attention::NeedsYou));
    }

    #[test]
    fn together_chats_say_all_their_work_and_the_most_urgent_they_have_for_the_person() {
        let working = Activity::of(&chat(Status::Working, None, false));
        let failed = Activity::of(&chat(Status::Failed, None, true));
        let unread = Activity::of(&chat(Status::Idle, None, true));
        let together: Activity = [unread, working, failed].into_iter().sum();
        assert!(together.work.turn);
        assert_eq!(together.attention, Some(Attention::Failed));
        assert_eq!(
            together.with_waiting(true).attention,
            Some(Attention::NeedsYou)
        );
        assert_eq!(together.with_waiting(false), together);
    }
}
