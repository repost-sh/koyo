//! A thread's queue as the phone works it (`docs/chat.md` 5.3): the messages sent while a turn
//! was on, each waiting for a turn of its own. What the Mac does from a waiting message's bubble
//! and from the drawer of a queue that's held, the phone asks of the host here: one message sent
//! now, changed or taken off, and all of them let go or taken off.

use std::sync::Arc;

use futures::executor::block_on;
use koyo_chat_api::ids::{RunId, ThreadId};
use koyo_chat_api::methods::{
    EditParams, QueueEdit, QueueRemove, QueueResume, QueueSendNow, RunParams, ThreadParams,
};
use koyo_pool_api::DeviceId;
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::services::Services;
use crate::shared::Shared;

/// What the app does to a thread's queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueAct {
    /// Lets it go on, which a stop, a failure or a restart held for a person: its first message
    /// starts now, and each after it as the turn before it ends.
    Resume,
    /// Takes every message that waits off it.
    Clear,
    /// Sends the message `run` waits to send now, whether the queue is held: into the turn
    /// that's on, where its agent takes one, or as a turn of its own with none on.
    SendNow { run: RunId },
    /// Takes the message `run` waits to send off it.
    Remove { run: RunId },
    /// The message `run` waits to send says `text` now, with the files it sends.
    Edit { run: RunId, text: String },
}

/// Does `act` to the queue of `thread` on `host`.
pub fn act(
    shared: &Arc<Shared>,
    host: DeviceId,
    thread: ThreadId,
    act: QueueAct,
) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let chats = &services.chats;
    let of_run = |run_id| RunParams {
        thread_id: thread.clone(),
        run_id,
    };
    match act {
        QueueAct::Resume => {
            let params = ThreadParams { thread_id: thread };
            shared.answer(host, chats.request::<QueueResume>(&params)).map(drop)
        }
        QueueAct::Clear => clear(shared, &services, host, thread),
        QueueAct::SendNow { run } => {
            shared.answer(host, chats.request::<QueueSendNow>(&of_run(run))).map(drop)
        }
        QueueAct::Remove { run } => {
            shared.answer(host, chats.request::<QueueRemove>(&of_run(run))).map(drop)
        }
        QueueAct::Edit { run, text } => {
            let key = (host, thread);
            let attachments = (shared.chats_open.held.lock().replica(&key))
                .and_then(|replica| replica.queued_run(&run))
                .map(|queued| queued.prompt.attachments.clone())
                .ok_or_else(|| PhoneError::Failed("That message isn't queued anymore.".into()))?;
            let params = EditParams {
                thread_id: key.1,
                run_id: run,
                text,
                attachments,
            };
            shared.answer(host, chats.request::<QueueEdit>(&params)).map(drop)
        }
    }
}

/// Takes every message that waits to be sent off the queue of `thread` on `host`, as the thread
/// kept here has them: each is asked off in its place after the one before, as the Mac's Clear
/// asks, and the first that couldn't be is what's answered.
fn clear(
    shared: &Arc<Shared>,
    services: &Services,
    host: DeviceId,
    thread: ThreadId,
) -> Result<(), PhoneError> {
    let key = (host, thread);
    let queued: Vec<RunId> = {
        let held = shared.chats_open.held.lock();
        let replica = held.replica(&key);
        replica.map_or_else(Vec::new, |replica| {
            replica.queued().map(|run| run.id.clone()).collect()
        })
    };
    let asked: Vec<_> = (queued.into_iter())
        .map(|run| {
            services.chats.ordered::<QueueRemove>(RunParams {
                thread_id: key.1.clone(),
                run_id: run,
            })
        })
        .collect();
    let removed: Vec<_> = asked.into_iter().map(block_on).collect();
    (removed.into_iter()).try_for_each(|removed| shared.answer(host, removed).map(drop))
}
