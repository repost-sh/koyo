//! The chats (`chats.proto`).

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use crate::convert::records::place;
use crate::convert::{all, chosen, enumerated, enumeration, given, number, read_all};
use crate::ops::chat::{
    ChatChanged, ChatChoices, ChatChoicesInput, ChatCreateInput, ChatCreated, ChatEffort, ChatInfo,
    ChatInput, ChatListInput, ChatListOutput, ChatMessage, ChatMode, ChatModelChoice, ChatNeeds,
    ChatReadInput, ChatReadOutput, ChatRole, ChatRunsWith, ChatSendInput, ChatSent, ChatSetInput,
    ChatStatus, ChatStopped,
};

enumeration!(ChatStatus {
    Idle,
    Working,
    Failed,
});

enumeration!(ChatNeeds {
    Approval,
    Question,
    Plan,
});

enumeration!(ChatRole { User, Assistant });

enumeration!(ChatEffort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
});

enumeration!(ChatMode {
    Ask,
    AcceptEdits,
    Auto,
    FullAccess,
});

impl From<ChatRunsWith> for pb::RunsWith {
    fn from(value: ChatRunsWith) -> Self {
        pb::RunsWith {
            model: value.model.unwrap_or_default(),
            model_name: value.model_name.unwrap_or_default(),
            effort: number::<_, pb::ChatEffort>(value.effort),
            mode: number::<_, pb::ChatMode>(value.mode),
            fast: value.fast,
            plan: value.plan,
        }
    }
}

impl TryFrom<pb::RunsWith> for ChatRunsWith {
    type Error = Invalid;

    fn try_from(value: pb::RunsWith) -> Result<Self, Invalid> {
        Ok(ChatRunsWith {
            model: given(value.model),
            model_name: given(value.model_name),
            effort: chosen::<pb::ChatEffort, _>(value.effort, "an effort")?,
            mode: chosen::<pb::ChatMode, _>(value.mode, "a mode")?,
            fast: value.fast,
            plan: value.plan,
        })
    }
}

/// What a chat runs with, as a response carries it.
fn runs_with(value: Option<pb::RunsWith>) -> Result<ChatRunsWith, Invalid> {
    required(value, "what the chat runs with")?.try_into()
}

impl From<ChatInfo> for pb::Chat {
    fn from(value: ChatInfo) -> Self {
        pb::Chat {
            id: value.id,
            title: value.title,
            provider: value.provider.unwrap_or_default(),
            worktree: value.worktree,
            status: i32::from(pb::ChatStatus::from(value.status)),
            needs: number::<_, pb::ChatNeeds>(value.needs),
            queued: value.queued,
            unread: value.unread,
            open: value.open,
            updated_at_ms: value.updated_at.unwrap_or_default(),
            runs_with: Some(value.runs_with.into()),
        }
    }
}

impl TryFrom<pb::Chat> for ChatInfo {
    type Error = Invalid;

    fn try_from(value: pb::Chat) -> Result<Self, Invalid> {
        Ok(ChatInfo {
            id: value.id,
            title: value.title,
            provider: given(value.provider),
            worktree: value.worktree,
            status: enumerated::<pb::ChatStatus, _>(value.status, "a chat's status")?,
            needs: chosen::<pb::ChatNeeds, _>(value.needs, "what a chat needs")?,
            queued: value.queued,
            unread: value.unread,
            open: value.open,
            updated_at: given(value.updated_at_ms),
            runs_with: runs_with(value.runs_with)?,
        })
    }
}

impl TryFrom<ChatListInput> for pb::ListChatsRequest {
    type Error = Invalid;

    fn try_from(value: ChatListInput) -> Result<Self, Invalid> {
        Ok(pb::ListChatsRequest {
            worktree: value.worktree.unwrap_or_default(),
            all: value.all.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ListChatsRequest> for ChatListInput {
    type Error = Invalid;

    fn try_from(value: pb::ListChatsRequest) -> Result<Self, Invalid> {
        Ok(ChatListInput {
            worktree: given(value.worktree),
            all: given(value.all),
        })
    }
}

impl From<ChatListOutput> for pb::ListChatsResponse {
    fn from(value: ChatListOutput) -> Self {
        pb::ListChatsResponse {
            chats: all(value.chats),
        }
    }
}

impl TryFrom<pb::ListChatsResponse> for ChatListOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListChatsResponse) -> Result<Self, Invalid> {
        Ok(ChatListOutput {
            chats: read_all(value.chats)?,
        })
    }
}

impl TryFrom<ChatChoicesInput> for pb::GetChatChoicesRequest {
    type Error = Invalid;

    fn try_from(value: ChatChoicesInput) -> Result<Self, Invalid> {
        Ok(pb::GetChatChoicesRequest {
            worktree: value.worktree.unwrap_or_default(),
            provider: value.provider.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::GetChatChoicesRequest> for ChatChoicesInput {
    type Error = Invalid;

    fn try_from(value: pb::GetChatChoicesRequest) -> Result<Self, Invalid> {
        Ok(ChatChoicesInput {
            worktree: given(value.worktree),
            provider: given(value.provider),
        })
    }
}

impl From<ChatChoices> for pb::GetChatChoicesResponse {
    fn from(value: ChatChoices) -> Self {
        pb::GetChatChoicesResponse {
            models: (value.models.into_iter())
                .map(|model| pb::ModelChoice {
                    id: model.id,
                    name: model.name,
                    row: model.row.unwrap_or_default(),
                    efforts: (model.efforts.into_iter())
                        .map(|effort| i32::from(pb::ChatEffort::from(effort)))
                        .collect(),
                    fast: model.fast,
                    auto: model.auto,
                })
                .collect(),
            modes: (value.modes.into_iter())
                .map(|mode| i32::from(pb::ChatMode::from(mode)))
                .collect(),
            defaults: Some(value.defaults.into()),
        }
    }
}

impl TryFrom<pb::GetChatChoicesResponse> for ChatChoices {
    type Error = Invalid;

    fn try_from(value: pb::GetChatChoicesResponse) -> Result<Self, Invalid> {
        Ok(ChatChoices {
            models: (value.models.into_iter())
                .map(|model| {
                    Ok(ChatModelChoice {
                        id: model.id,
                        name: model.name,
                        row: given(model.row),
                        efforts: (model.efforts.into_iter())
                            .map(|effort| enumerated::<pb::ChatEffort, _>(effort, "an effort"))
                            .collect::<Result<_, _>>()?,
                        fast: model.fast,
                        auto: model.auto,
                    })
                })
                .collect::<Result<_, Invalid>>()?,
            modes: (value.modes.into_iter())
                .map(|mode| enumerated::<pb::ChatMode, _>(mode, "a mode"))
                .collect::<Result<_, _>>()?,
            defaults: runs_with(value.defaults)?,
        })
    }
}

impl TryFrom<ChatReadInput> for pb::ReadChatRequest {
    type Error = Invalid;

    fn try_from(value: ChatReadInput) -> Result<Self, Invalid> {
        Ok(pb::ReadChatRequest {
            chat: value.chat,
            turns: value.turns.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ReadChatRequest> for ChatReadInput {
    type Error = Invalid;

    fn try_from(value: pb::ReadChatRequest) -> Result<Self, Invalid> {
        Ok(ChatReadInput {
            chat: value.chat,
            turns: given(value.turns),
        })
    }
}

impl From<ChatReadOutput> for pb::ReadChatResponse {
    fn from(value: ChatReadOutput) -> Self {
        pb::ReadChatResponse {
            status: i32::from(pb::ChatStatus::from(value.status)),
            messages: (value.messages.into_iter())
                .map(|message| pb::ChatMessage {
                    role: i32::from(pb::ChatRole::from(message.role)),
                    text: message.text,
                })
                .collect(),
        }
    }
}

impl TryFrom<pb::ReadChatResponse> for ChatReadOutput {
    type Error = Invalid;

    fn try_from(value: pb::ReadChatResponse) -> Result<Self, Invalid> {
        Ok(ChatReadOutput {
            status: enumerated::<pb::ChatStatus, _>(value.status, "a chat's status")?,
            messages: (value.messages.into_iter())
                .map(|message| {
                    Ok(ChatMessage {
                        role: enumerated::<pb::ChatRole, _>(message.role, "who said it")?,
                        text: message.text,
                    })
                })
                .collect::<Result<_, Invalid>>()?,
        })
    }
}

said_as!(ChatInput { chat } in OpenChatRequest, StopChatRequest);

impl TryFrom<ChatCreateInput> for pb::CreateChatRequest {
    type Error = Invalid;

    fn try_from(value: ChatCreateInput) -> Result<Self, Invalid> {
        Ok(pb::CreateChatRequest {
            worktree: value.worktree.unwrap_or_default(),
            text: value.text,
            provider: value.provider.unwrap_or_default(),
            model: value.model.unwrap_or_default(),
            effort: number::<_, pb::ChatEffort>(value.effort),
            mode: number::<_, pb::ChatMode>(value.mode),
            fast: value.fast.unwrap_or_default(),
            plan: value.plan.unwrap_or_default(),
            select: Some(value.select),
        })
    }
}

impl TryFrom<pb::CreateChatRequest> for ChatCreateInput {
    type Error = Invalid;

    fn try_from(value: pb::CreateChatRequest) -> Result<Self, Invalid> {
        Ok(ChatCreateInput {
            worktree: given(value.worktree),
            text: value.text,
            provider: given(value.provider),
            model: given(value.model),
            effort: chosen::<pb::ChatEffort, _>(value.effort, "an effort")?,
            mode: chosen::<pb::ChatMode, _>(value.mode, "a mode")?,
            fast: given(value.fast),
            plan: given(value.plan),
            select: value.select.unwrap_or_default(),
        })
    }
}

impl From<ChatCreated> for pb::CreateChatResponse {
    fn from(value: ChatCreated) -> Self {
        pb::CreateChatResponse {
            chat: value.chat,
            place: Some(value.place.into()),
            runs_with: Some(value.runs_with.into()),
        }
    }
}

impl TryFrom<pb::CreateChatResponse> for ChatCreated {
    type Error = Invalid;

    fn try_from(value: pb::CreateChatResponse) -> Result<Self, Invalid> {
        Ok(ChatCreated {
            chat: value.chat,
            place: place(value.place)?,
            runs_with: runs_with(value.runs_with)?,
        })
    }
}

impl TryFrom<ChatSendInput> for pb::SendToChatRequest {
    type Error = Invalid;

    fn try_from(value: ChatSendInput) -> Result<Self, Invalid> {
        Ok(pb::SendToChatRequest {
            chat: value.chat,
            text: value.text,
            queue: value.queue.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::SendToChatRequest> for ChatSendInput {
    type Error = Invalid;

    fn try_from(value: pb::SendToChatRequest) -> Result<Self, Invalid> {
        Ok(ChatSendInput {
            chat: value.chat,
            text: value.text,
            queue: given(value.queue),
        })
    }
}

impl From<ChatSent> for pb::SendToChatResponse {
    fn from(value: ChatSent) -> Self {
        pb::SendToChatResponse { turn: value.turn }
    }
}

impl TryFrom<pb::SendToChatResponse> for ChatSent {
    type Error = Invalid;

    fn try_from(value: pb::SendToChatResponse) -> Result<Self, Invalid> {
        Ok(ChatSent { turn: value.turn })
    }
}

impl TryFrom<ChatSetInput> for pb::ConfigureChatRequest {
    type Error = Invalid;

    fn try_from(value: ChatSetInput) -> Result<Self, Invalid> {
        Ok(pb::ConfigureChatRequest {
            chat: value.chat,
            model: value.model,
            effort: value.effort.map(|it| i32::from(pb::ChatEffort::from(it))),
            mode: value.mode.map(|it| i32::from(pb::ChatMode::from(it))),
            fast: value.fast,
            plan: value.plan,
        })
    }
}

impl TryFrom<pb::ConfigureChatRequest> for ChatSetInput {
    type Error = Invalid;

    fn try_from(value: pb::ConfigureChatRequest) -> Result<Self, Invalid> {
        Ok(ChatSetInput {
            chat: value.chat,
            model: value.model,
            effort: (value.effort)
                .map(|it| enumerated::<pb::ChatEffort, _>(it, "an effort"))
                .transpose()?,
            mode: (value.mode)
                .map(|it| enumerated::<pb::ChatMode, _>(it, "a mode"))
                .transpose()?,
            fast: value.fast,
            plan: value.plan,
        })
    }
}

impl From<ChatChanged> for pb::ConfigureChatResponse {
    fn from(value: ChatChanged) -> Self {
        pb::ConfigureChatResponse {
            runs_with: Some(value.runs_with.into()),
        }
    }
}

impl TryFrom<pb::ConfigureChatResponse> for ChatChanged {
    type Error = Invalid;

    fn try_from(value: pb::ConfigureChatResponse) -> Result<Self, Invalid> {
        Ok(ChatChanged {
            runs_with: runs_with(value.runs_with)?,
        })
    }
}

impl From<ChatStopped> for pb::StopChatResponse {
    fn from(ChatStopped {}: ChatStopped) -> Self {
        pb::StopChatResponse {}
    }
}

impl TryFrom<pb::StopChatResponse> for ChatStopped {
    type Error = Invalid;

    fn try_from(pb::StopChatResponse {}: pb::StopChatResponse) -> Result<Self, Invalid> {
        Ok(ChatStopped {})
    }
}
