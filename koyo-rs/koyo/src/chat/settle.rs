//! Which chats have tabs, as the host says (`docs/chat.md` 5.2, D13): the panes follow each
//! chat's `tab_open` at every list and summary, whichever client changed it, so a chat closed on
//! one device closes on all. A request of this client that changes it is answered on a path of
//! its own while the events come on theirs, so a summary from before the answer may be taken in
//! after it. A chat with such a request unsettled isn't followed until the answer is taken in and
//! the request's mark comes, behind every event the host sent before the answer.

use gpui_kit::{Context, Task};
use koyo_agent::client::ClientError;
use koyo_agent::ids::ThreadId;
use koyo_agent::methods::{
    CreateParams, Method, TabParams, ThreadParams, ThreadsCreate, ThreadsFork, ThreadsTab,
};
use koyo_agent::model::Thread;
use koyo_agent::session::Mark;

use super::{Chats, ChatsEvent, logged};

/// A request of this client that changes which chats have tabs, until it settles.
pub(super) struct Settling {
    /// The chat it's of; a chat being made has none until the host answers with it.
    thread: Option<ThreadId>,
    /// Whether its mark came: every event the host sent before the answer is in.
    heard: bool,
    /// Whether its answer is taken in: a chat made here is held by its pane.
    taken_in: bool,
}

impl Chats {
    /// Tells the host whether a tab shows thread `id` (`SetThreadTab`). The chat waits for the
    /// answer to settle before the panes follow what the host says of its tab again.
    pub(super) fn set_tab_open(&mut self, id: &ThreadId, open: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return;
        };
        let params = TabParams {
            thread_id: id.clone(),
            open,
        };
        let (mark, answer) = client.ordered_marked::<ThreadsTab>(params);
        let settling = Settling {
            thread: Some(id.clone()),
            heard: false,
            taken_in: true,
        };
        self.settling.insert(mark, settling);
        logged(answer, "noting a chat's tab", cx);
    }

    /// Makes a chat as `params` say, reaching the host first so it hears the person's
    /// preferences before it opens the chat's session. No chat no pane shows gets a tab from
    /// what the host says until the one made has its pane (`Chats::placed`).
    pub(crate) fn create(
        &mut self,
        params: CreateParams,
        cx: &mut Context<Self>,
    ) -> Task<Result<Thread, ClientError>> {
        self.make_thread::<ThreadsCreate>(params, cx)
    }

    /// Forks thread `id` into a new branched conversation on the host, settling its tab like
    /// [`Chats::create`].
    pub(crate) fn fork(
        &mut self,
        id: &ThreadId,
        cx: &mut Context<Self>,
    ) -> Task<Result<Thread, ClientError>> {
        let params = ThreadParams {
            thread_id: id.clone(),
        };
        self.make_thread::<ThreadsFork>(params, cx)
    }

    fn make_thread<M: Method<Result = Thread>>(
        &mut self,
        params: M::Params,
        cx: &mut Context<Self>,
    ) -> Task<Result<Thread, ClientError>> {
        self.connect(cx);
        let Some(client) = self.client() else {
            return Task::ready(Err(ClientError::Closed));
        };
        let (mark, made) = client.ordered_marked::<M>(params);
        let settling = Settling {
            thread: None,
            heard: false,
            taken_in: false,
        };
        self.settling.insert(mark, settling);
        cx.spawn(async move |chats, cx| {
            let made = made.await;
            let id = made.as_ref().ok().map(|thread| thread.id.clone());
            chats.update(cx, |chats, cx| chats.made(mark, id, cx)).ok();
            made
        })
    }

    /// The host answered the request `mark` that makes a chat: with the chat's id, which a
    /// pane is about to hold, or `None` as it made none.
    fn made(&mut self, mark: Mark, id: Option<ThreadId>, cx: &mut Context<Self>) {
        match (id, self.settling.get_mut(&mark)) {
            (Some(id), Some(settling)) => settling.thread = Some(id),
            (None, Some(_)) => {
                self.settling.remove(&mark);
                cx.emit(ChatsEvent::Summaries);
            }
            (_, None) => {}
        }
    }

    /// A pane holds chat `id`, made here: the answer that made it is taken in.
    pub(crate) fn placed(&mut self, id: &ThreadId, cx: &mut Context<Self>) {
        for settling in self.settling.values_mut() {
            if settling.thread.as_ref() == Some(id) {
                settling.taken_in = true;
            }
        }
        self.settle(cx);
    }

    /// The marks `heard` came: every event the host sent before their answers is in.
    pub(super) fn heard_settled(&mut self, heard: Vec<Mark>, cx: &mut Context<Self>) {
        if heard.is_empty() {
            return;
        }
        for mark in heard {
            if let Some(settling) = self.settling.get_mut(&mark) {
                settling.heard = true;
            }
        }
        self.settle(cx);
    }

    /// Lets go of the requests that settled, and has the panes follow if any did.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let unsettled = self.settling.len();
        (self.settling).retain(|_, settling| !(settling.heard && settling.taken_in));
        if self.settling.len() != unsettled {
            cx.emit(ChatsEvent::Summaries);
        }
    }

    /// Whether the panes may follow what the host says of chat `id`'s tab now: not while a
    /// request of this client that changes it is unsettled, nor, to give it a tab, while a chat
    /// made here is unanswered, as it may be that one.
    pub(crate) fn tab_settled(&self, id: &ThreadId, opening: bool) -> bool {
        (self.settling.values()).all(|settling| match &settling.thread {
            Some(thread) => thread != id,
            None => !opening,
        })
    }
}
