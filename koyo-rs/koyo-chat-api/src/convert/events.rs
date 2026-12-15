//! What the host tells as it comes, both ways: each change to the chats as lists show them, as
//! `FollowThreads` tells it, and each change to a chat open, as its `OpenThread` tells it. A
//! change of a kind this side doesn't know is passed over.

use koyo_proto::chat::v1 as pb;
use koyo_proto::chat::v1::open_thread_response::Kind as OpenKind;
use koyo_proto::chat::v1::threads_event::Kind;
use koyo_rpc::call::{Invalid, required};

use super::said;
use crate::client::Followed;
use crate::events::{Appended, Changed, Event, HostNotice, Removed, RunsBeside};
use crate::ids::{ItemId, ThreadId};
use crate::methods::Rows;
use crate::moves::FolderHeld;

impl TryFrom<pb::Threads> for Followed {
    type Error = Invalid;

    fn try_from(wire: pb::Threads) -> Result<Self, Invalid> {
        Ok(Followed {
            summaries: (wire.summaries.into_iter())
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            cli_chats: (wire.cli_chats.into_iter())
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            held: wire.held,
        })
    }
}

impl From<Followed> for pb::Threads {
    fn from(followed: Followed) -> Self {
        pb::Threads {
            summaries: followed.summaries.into_iter().map(Into::into).collect(),
            cli_chats: followed.cli_chats.into_iter().map(Into::into).collect(),
            held: followed.held,
        }
    }
}

impl TryFrom<pb::ThreadsEvent> for Event {
    type Error = Invalid;

    fn try_from(wire: pb::ThreadsEvent) -> Result<Self, Invalid> {
        Ok(match required(wire.kind, "kind")? {
            Kind::Summary(summary) => Event::ThreadSummary(summary.try_into()?),
            Kind::Removed(thread) => Event::ThreadRemoved(Removed {
                thread_id: ThreadId(thread),
            }),
            Kind::FolderHeld(held) => Event::FolderHeld(FolderHeld {
                cwd: held.cwd,
                held: held.held,
            }),
            Kind::ProvidersChanged(pb::ProvidersChanged {}) => Event::ProvidersChanged,
            Kind::AccountLimits(limits) => Event::AccountLimits(limits.try_into()?),
            Kind::CliSummary(summary) => Event::CliSummary(summary.try_into()?),
            Kind::Notice(notice) => Event::HostNotice(HostNotice {
                level: said(notice.level, "level")?,
                message: notice.message,
            }),
        })
    }
}

/// A change to the chats as lists show them, as `FollowThreads` tells it; none for a change to
/// a chat open, which its own stream tells.
pub fn threads_event(event: Event) -> Option<pb::ThreadsEvent> {
    let kind = match event {
        Event::ThreadSummary(summary) => Kind::Summary(summary.into()),
        Event::ThreadRemoved(removed) => Kind::Removed(removed.thread_id.0),
        Event::FolderHeld(held) => Kind::FolderHeld(pb::FolderHeld {
            cwd: held.cwd,
            held: held.held,
        }),
        Event::ProvidersChanged => Kind::ProvidersChanged(pb::ProvidersChanged {}),
        Event::AccountLimits(limits) => Kind::AccountLimits(limits.into()),
        Event::CliSummary(summary) => Kind::CliSummary(summary.into()),
        Event::HostNotice(notice) => Kind::Notice(pb::HostNotice {
            level: super::Enum::number(notice.level),
            message: notice.message,
        }),
        Event::ThreadChanged(_) | Event::ThreadBeside(_) | Event::ItemAppended(_) => return None,
    };
    Some(pb::ThreadsEvent { kind: Some(kind) })
}

/// What a message of the stream of chat `thread`, open, says changed of it; none for one of a
/// kind this side doesn't know.
pub fn thread_event(
    thread: &ThreadId,
    message: pb::OpenThreadResponse,
) -> Result<Option<Event>, Invalid> {
    Ok(Some(match message.kind {
        Some(OpenKind::Changed(changed)) => {
            let rows = Rows::try_from(required(changed.rows, "rows")?)?;
            Event::ThreadChanged(Box::new(Changed {
                thread_id: thread.clone(),
                seq: changed.seq,
                thread: changed.thread.map(TryInto::try_into).transpose()?,
                runs: rows.runs,
                items: rows.items,
                requests: rows.requests,
            }))
        }
        Some(OpenKind::Beside(beside)) => Event::ThreadBeside(RunsBeside {
            thread_id: thread.clone(),
            beside: beside.into(),
        }),
        Some(OpenKind::Appended(appended)) => Event::ItemAppended(Appended {
            thread_id: thread.clone(),
            item_id: ItemId(appended.item_id),
            text: appended.text,
        }),
        Some(OpenKind::Snapshot(_)) | None => return Ok(None),
    }))
}

/// A change to a chat open, as its `OpenThread` tells it; none for a change to the chats as
/// lists show them, which `FollowThreads` tells.
pub fn open_thread_event(event: Event) -> Option<pb::OpenThreadResponse> {
    let kind = match event {
        Event::ThreadChanged(changed) => {
            let Changed {
                seq,
                thread,
                runs,
                items,
                requests,
                ..
            } = *changed;
            OpenKind::Changed(pb::ThreadChange {
                seq,
                thread: thread.map(Into::into),
                rows: Some(
                    Rows {
                        runs,
                        items,
                        requests,
                    }
                    .into(),
                ),
            })
        }
        Event::ThreadBeside(beside) => OpenKind::Beside(beside.beside.into()),
        Event::ItemAppended(appended) => OpenKind::Appended(pb::Appended {
            item_id: appended.item_id.0,
            text: appended.text,
        }),
        _ => return None,
    };
    Some(pb::OpenThreadResponse { kind: Some(kind) })
}
