//! Each call as the host side reads it: what's asked, from its request, and the answer, as its
//! response; what a stand-in for the host serves a test with (`crate::stand_in`).

use koyo_proto::chat::v1 as pb;
use koyo_proto::chat::v1::launch_cli_chat_response::Launch as WireLaunch;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::json::from_wire;

use super::{Enum, said};
use crate::cli::{
    AskParams, CliOpenParams, ForgetParams, Launch, LaunchParams, ReportParams, Reported,
    SetupParams,
};
use crate::ids::{CliChatId, RequestId, RunId, ThreadId};
use crate::methods::{
    Catalog, CatalogParams, Compacting, CreateParams, EditParams, Empty, FilesBackAnswer,
    HistoryParams, HostStatus, OpenParams, RespondParams, Rewound, Rows, RunParams, SendParams,
    Sent, SentNow, StatusParams, StopParams, TabParams, ThreadParams, UpdateParams,
};
use crate::model::Thread;
use crate::moves::{Chats, Folder, OfMove, TakeInParams};
use crate::providers::{Preferences, ProviderStatus};

/// Requests that ask nothing.
macro_rules! of_nothing {
    ($($request:ident),*) => {$(
        impl From<pb::$request> for Empty {
            fn from(_: pb::$request) -> Self {
                Empty {}
            }
        }
    )*};
}

of_nothing!(ShutdownRequest, GetHostStatusRequest, ReloadMachineRequest);

/// Requests that name a chat alone.
macro_rules! of_thread {
    ($($request:ident),*) => {$(
        impl From<pb::$request> for ThreadParams {
            fn from(wire: pb::$request) -> Self {
                ThreadParams { thread_id: ThreadId(wire.thread_id) }
            }
        }
    )*};
}

of_thread!(
    MarkThreadReadRequest,
    DeleteThreadRequest,
    ForkThreadRequest,
    CompactThreadRequest,
    ResumeQueueRequest
);

/// Requests that name a turn of a chat.
macro_rules! of_run {
    ($($request:ident),*) => {$(
        impl From<pb::$request> for RunParams {
            fn from(wire: pb::$request) -> Self {
                RunParams { thread_id: ThreadId(wire.thread_id), run_id: RunId(wire.run_id) }
            }
        }
    )*};
}

of_run!(
    GetFilesBackRequest,
    RemoveQueuedRequest,
    SendQueuedNowRequest
);

/// Responses that say the call was done.
macro_rules! done {
    ($($response:ident),*) => {$(
        impl From<Empty> for pb::$response {
            fn from(_: Empty) -> Self {
                pb::$response {}
            }
        }
    )*};
}

done!(
    ShutdownResponse,
    SetPreferencesResponse,
    ReloadMachineResponse,
    DeleteThreadResponse,
    StopTurnResponse,
    RemoveQueuedResponse,
    EditQueuedResponse,
    ResumeQueueResponse,
    RespondToRequestResponse,
    AskCliChatResponse,
    SetUpCliResponse,
    ForgetCliChatResponse,
    OpenCliChatResponse,
    CloseCliChatResponse,
    ReleaseHoldResponse,
    TakeInResponse,
    ForgetChatsResponse
);

impl From<HostStatus> for pb::GetHostStatusResponse {
    fn from(status: HostStatus) -> Self {
        pb::GetHostStatusResponse {
            release: status.release,
            version: status.version,
            pid: status.pid,
            busy: status.busy,
        }
    }
}

impl TryFrom<pb::SetPreferencesRequest> for Preferences {
    type Error = Invalid;

    fn try_from(wire: pb::SetPreferencesRequest) -> Result<Self, Invalid> {
        required(wire.preferences, "preferences")?.try_into()
    }
}

impl From<pb::ListProvidersRequest> for StatusParams {
    fn from(wire: pb::ListProvidersRequest) -> Self {
        StatusParams {
            refresh: wire.refresh,
        }
    }
}

/// How each provider stands, as `ListProviders` answers it.
pub fn providers(providers: Vec<ProviderStatus>) -> pb::ListProvidersResponse {
    pb::ListProvidersResponse {
        providers: providers.into_iter().map(Into::into).collect(),
    }
}

impl From<pb::GetCatalogRequest> for CatalogParams {
    fn from(wire: pb::GetCatalogRequest) -> Self {
        CatalogParams {
            provider: wire.provider,
            cwd: wire.cwd,
            commands: Some(wire.commands),
        }
    }
}

impl From<Catalog> for pb::GetCatalogResponse {
    fn from(catalog: Catalog) -> Self {
        pb::GetCatalogResponse {
            catalog: Some(catalog.into()),
        }
    }
}

impl TryFrom<pb::CreateThreadRequest> for CreateParams {
    type Error = Invalid;

    fn try_from(wire: pb::CreateThreadRequest) -> Result<Self, Invalid> {
        Ok(CreateParams {
            cwd: wire.cwd,
            provider: wire.provider,
            model: wire.model,
            effort: Enum::of(wire.effort)?,
            fast: wire.fast,
            permission: Enum::of(wire.permission)?,
            plan: wire.plan,
            context_window: wire.context_window,
            brief: Enum::of(wire.brief)?,
            additional_directories: wire.additional_directories,
            agent: wire.agent,
        })
    }
}

/// A forked chat made, and how many changes the session's follow of the chats was told before it.
impl From<Thread> for pb::ForkThreadResponse {
    fn from(thread: Thread) -> Self {
        pb::ForkThreadResponse {
            thread: Some(thread.into()),
            told: 0,
        }
    }
}

/// A chat made, and how many changes the session's follow of the chats was told before it.
pub fn created(thread: Thread, told: u64) -> pb::CreateThreadResponse {
    pb::CreateThreadResponse {
        thread: Some(thread.into()),
        told,
    }
}

impl From<pb::OpenThreadRequest> for OpenParams {
    fn from(wire: pb::OpenThreadRequest) -> Self {
        OpenParams {
            thread_id: ThreadId(wire.thread_id),
            since_seq: wire.since_seq,
        }
    }
}

impl From<pb::GetThreadHistoryRequest> for HistoryParams {
    fn from(wire: pb::GetThreadHistoryRequest) -> Self {
        HistoryParams {
            thread_id: ThreadId(wire.thread_id),
            before: wire.before.map(RunId),
            runs: wire.runs,
        }
    }
}

impl From<Rows> for pb::GetThreadHistoryResponse {
    fn from(rows: Rows) -> Self {
        pb::GetThreadHistoryResponse {
            rows: Some(rows.into()),
        }
    }
}

impl TryFrom<pb::UpdateThreadRequest> for UpdateParams {
    type Error = Invalid;

    fn try_from(wire: pb::UpdateThreadRequest) -> Result<Self, Invalid> {
        Ok(UpdateParams {
            thread_id: ThreadId(wire.thread_id),
            title: wire.title,
            model: wire.model.map(|choice| choice.model),
            effort: wire
                .effort
                .map(|choice| Enum::of(choice.effort))
                .transpose()?,
            fast: wire.fast,
            permission: wire
                .permission
                .map(|choice| Enum::of(choice.mode))
                .transpose()?,
            plan: wire.plan,
            context_window: wire.context_window.map(|choice| choice.context_window),
        })
    }
}

impl From<Thread> for pb::UpdateThreadResponse {
    fn from(thread: Thread) -> Self {
        pb::UpdateThreadResponse {
            thread: Some(thread.into()),
        }
    }
}

impl From<pb::SetThreadTabRequest> for TabParams {
    fn from(wire: pb::SetThreadTabRequest) -> Self {
        TabParams {
            thread_id: ThreadId(wire.thread_id),
            open: wire.open,
        }
    }
}

impl From<FilesBackAnswer> for pb::GetFilesBackResponse {
    fn from(answer: FilesBackAnswer) -> Self {
        pb::GetFilesBackResponse {
            files_back: answer.files_back.map(|back| pb::FilesBack {
                files: back.files,
                insertions: back.insertions,
                deletions: back.deletions,
                blocked: back.blocked,
            }),
        }
    }
}

impl From<pb::RewindThreadRequest> for crate::methods::RewindParams {
    fn from(wire: pb::RewindThreadRequest) -> Self {
        crate::methods::RewindParams {
            thread_id: ThreadId(wire.thread_id),
            run_id: RunId(wire.run_id),
            restore_files: wire.restore_files,
        }
    }
}

impl From<Rewound> for pb::RewindThreadResponse {
    fn from(rewound: Rewound) -> Self {
        pb::RewindThreadResponse {
            prompt: Some(rewound.prompt.into()),
        }
    }
}

impl TryFrom<pb::SendTurnRequest> for SendParams {
    type Error = Invalid;

    fn try_from(wire: pb::SendTurnRequest) -> Result<Self, Invalid> {
        Ok(SendParams {
            thread_id: ThreadId(wire.thread_id),
            prompt: required(wire.prompt, "prompt")?.into(),
            delivery: said(wire.delivery, "delivery")?,
        })
    }
}

impl From<Sent> for pb::SendTurnResponse {
    fn from(sent: Sent) -> Self {
        pb::SendTurnResponse {
            run_id: sent.run_id.0,
            delivered: sent.delivered.number(),
        }
    }
}

impl From<pb::StopTurnRequest> for StopParams {
    fn from(wire: pb::StopTurnRequest) -> Self {
        StopParams {
            thread_id: ThreadId(wire.thread_id),
            force: wire.force,
        }
    }
}

impl From<Compacting> for pb::CompactThreadResponse {
    fn from(compacting: Compacting) -> Self {
        pb::CompactThreadResponse {
            run_id: compacting.run_id.0,
        }
    }
}

impl From<pb::EditQueuedRequest> for EditParams {
    fn from(wire: pb::EditQueuedRequest) -> Self {
        EditParams {
            thread_id: ThreadId(wire.thread_id),
            run_id: RunId(wire.run_id),
            text: wire.text,
            attachments: wire.attachments.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<SentNow> for pb::SendQueuedNowResponse {
    fn from(sent: SentNow) -> Self {
        pb::SendQueuedNowResponse {
            delivered: sent.delivered.number(),
        }
    }
}

impl TryFrom<pb::RespondToRequestRequest> for RespondParams {
    type Error = Invalid;

    fn try_from(wire: pb::RespondToRequestRequest) -> Result<Self, Invalid> {
        Ok(RespondParams {
            thread_id: ThreadId(wire.thread_id),
            request_id: RequestId(wire.request_id),
            response: required(wire.response, "response")?.try_into()?,
        })
    }
}

impl From<pb::LaunchCliChatRequest> for LaunchParams {
    fn from(wire: pb::LaunchCliChatRequest) -> Self {
        LaunchParams {
            provider: wire.provider,
            chat: CliChatId(wire.chat),
            cwd: wire.cwd,
        }
    }
}

impl From<Launch> for pb::LaunchCliChatResponse {
    fn from(launch: Launch) -> Self {
        let launch = match launch {
            Launch::Ready { program, args, env } => WireLaunch::Ready(pb::Ready {
                program,
                args,
                env: env.into_iter().collect(),
            }),
            Launch::Refused { message } => WireLaunch::Refused(message),
        };
        pb::LaunchCliChatResponse {
            launch: Some(launch),
        }
    }
}

impl From<pb::ReportCliChatRequest> for ReportParams {
    fn from(wire: pb::ReportCliChatRequest) -> Self {
        ReportParams {
            provider: wire.provider,
            chat: CliChatId(wire.chat),
            event: wire.event,
            payload: wire.payload.map_or(serde_json::Value::Null, from_wire),
        }
    }
}

impl From<Reported> for pb::ReportCliChatResponse {
    fn from(reported: Reported) -> Self {
        pb::ReportCliChatResponse {
            output: reported.output,
        }
    }
}

impl From<pb::AskCliChatRequest> for AskParams {
    fn from(wire: pb::AskCliChatRequest) -> Self {
        AskParams {
            chat: CliChatId(wire.chat),
            text: wire.text,
        }
    }
}

impl From<pb::SetUpCliRequest> for SetupParams {
    fn from(wire: pb::SetUpCliRequest) -> Self {
        SetupParams {
            provider: wire.provider,
            on: wire.on,
        }
    }
}

impl From<pb::ForgetCliChatRequest> for ForgetParams {
    fn from(wire: pb::ForgetCliChatRequest) -> Self {
        ForgetParams {
            chat: CliChatId(wire.chat),
        }
    }
}

impl From<pb::CloseCliChatRequest> for ForgetParams {
    fn from(wire: pb::CloseCliChatRequest) -> Self {
        ForgetParams {
            chat: CliChatId(wire.chat),
        }
    }
}

impl From<pb::OpenCliChatRequest> for CliOpenParams {
    fn from(wire: pb::OpenCliChatRequest) -> Self {
        CliOpenParams {
            chat: CliChatId(wire.chat),
            resume: wire.resume,
        }
    }
}

impl From<pb::ReleaseHoldRequest> for OfMove {
    fn from(wire: pb::ReleaseHoldRequest) -> Self {
        OfMove {
            r#move: wire.r#move,
        }
    }
}

impl From<pb::ListMoveChatsRequest> for Folder {
    fn from(wire: pb::ListMoveChatsRequest) -> Self {
        Folder { cwd: wire.cwd }
    }
}

impl From<pb::ForgetChatsRequest> for Folder {
    fn from(wire: pb::ForgetChatsRequest) -> Self {
        Folder { cwd: wire.cwd }
    }
}

impl From<Chats> for pb::ListMoveChatsResponse {
    fn from(chats: Chats) -> Self {
        pb::ListMoveChatsResponse {
            chats: chats.chats.into_iter().map(Into::into).collect(),
        }
    }
}

impl TryFrom<pb::TakeInRequest> for TakeInParams {
    type Error = Invalid;

    fn try_from(wire: pb::TakeInRequest) -> Result<Self, Invalid> {
        Ok(TakeInParams {
            arrival: required(wire.arrival, "arrival")?.try_into()?,
            piece: required(wire.piece, "piece")?.try_into()?,
        })
    }
}

/// The tab of a chat said, and how many changes the session's follow of the chats was told
/// before the answer.
pub fn tab_set(told: u64) -> pb::SetThreadTabResponse {
    pb::SetThreadTabResponse { told }
}
