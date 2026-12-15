//! A worktree's chats on the move, both ways: the pieces one host hands over and another takes
//! in, and what a move asks of a host's chats.

use koyo_proto::chat::v1 as pb;
use koyo_proto::chat::v1::handed::Kind;
use koyo_rpc::call::{Invalid, required};

use crate::ids::{CliChatId, ThreadId};
use crate::methods::Rows;
use crate::moves::{Chat, Handed, Holding};

impl From<Handed> for pb::Handed {
    fn from(piece: Handed) -> Self {
        let kind = match piece {
            Handed::Thread { thread, head } => Kind::Thread(pb::HandedThread {
                thread: Some((*thread).into()),
                head,
            }),
            Handed::Rows {
                thread_id,
                runs,
                items,
                requests,
            } => Kind::Rows(pb::HandedRows {
                thread_id: thread_id.0,
                rows: Some(
                    Rows {
                        runs,
                        items,
                        requests,
                    }
                    .into(),
                ),
            }),
            Handed::Cli {
                chat,
                provider,
                conversation,
            } => Kind::Cli(pb::HandedCli {
                chat: chat.0,
                provider,
                conversation,
            }),
            Handed::Attachment { file, offset, data } => Kind::Attachment(pb::HandedFile {
                file,
                offset,
                data: data.into(),
            }),
            Handed::Conversation {
                provider,
                id,
                path,
                offset,
                data,
            } => Kind::Conversation(pb::HandedConversation {
                provider,
                id,
                path,
                offset,
                data: data.into(),
            }),
        };
        pb::Handed { kind: Some(kind) }
    }
}

impl TryFrom<pb::Handed> for Handed {
    type Error = Invalid;

    fn try_from(wire: pb::Handed) -> Result<Self, Invalid> {
        Ok(match required(wire.kind, "kind")? {
            Kind::Thread(thread) => Handed::Thread {
                thread: Box::new(required(thread.thread, "thread")?.try_into()?),
                head: thread.head,
            },
            Kind::Rows(rows) => {
                let Rows {
                    runs,
                    items,
                    requests,
                } = required(rows.rows, "rows")?.try_into()?;
                Handed::Rows {
                    thread_id: ThreadId(rows.thread_id),
                    runs,
                    items,
                    requests,
                }
            }
            Kind::Cli(cli) => Handed::Cli {
                chat: CliChatId(cli.chat),
                provider: cli.provider,
                conversation: cli.conversation,
            },
            Kind::Attachment(file) => Handed::Attachment {
                file: file.file,
                offset: file.offset,
                data: file.data.to_vec(),
            },
            Kind::Conversation(file) => Handed::Conversation {
                provider: file.provider,
                id: file.id,
                path: file.path,
                offset: file.offset,
                data: file.data.to_vec(),
            },
        })
    }
}

impl From<Holding> for pb::HoldFolderRequest {
    fn from(holding: Holding) -> Self {
        pb::HoldFolderRequest {
            cwd: holding.cwd,
            r#move: holding.r#move,
        }
    }
}

impl From<Holding> for pb::HandOverRequest {
    fn from(holding: Holding) -> Self {
        pb::HandOverRequest {
            cwd: holding.cwd,
            r#move: holding.r#move,
        }
    }
}

impl From<pb::HoldFolderRequest> for Holding {
    fn from(wire: pb::HoldFolderRequest) -> Self {
        Holding {
            cwd: wire.cwd,
            r#move: wire.r#move,
        }
    }
}

impl From<pb::HandOverRequest> for Holding {
    fn from(wire: pb::HandOverRequest) -> Self {
        Holding {
            cwd: wire.cwd,
            r#move: wire.r#move,
        }
    }
}

impl From<Chat> for pb::MoveChat {
    fn from(chat: Chat) -> Self {
        pb::MoveChat {
            thread_id: chat.thread_id.0,
            at_work: chat.at_work,
        }
    }
}

impl From<pb::MoveChat> for Chat {
    fn from(wire: pb::MoveChat) -> Self {
        Chat {
            thread_id: ThreadId(wire.thread_id),
            at_work: wire.at_work,
        }
    }
}
