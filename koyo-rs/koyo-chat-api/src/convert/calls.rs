//! Each call a client makes as one request and one answer (`crate::methods`): what it asks, as
//! its request, and what it's answered, read from its response, with how many changes the
//! session's follow of the chats was told before it, where the response says.

use koyo_proto::chat::v1 as pb;
use koyo_proto::chat::v1::launch_cli_chat_response::Launch as WireLaunch;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::json::to_wire;

use super::{Enum, number, said};
use crate::cli::{
    AskParams, CliOpenParams, ForgetParams, Launch, LaunchParams, ReportParams, Reported,
    SetupParams,
};
use crate::client::Answer;
use crate::ids::RunId;
use crate::methods::{
    Catalog, CatalogParams, Compacting, CreateParams, EditParams, Empty, FilesBack,
    FilesBackAnswer, HistoryParams, HostStatus, OpenParams, RespondParams, Rewound, Rows,
    RunParams, SendParams, Sent, SentNow, StatusParams, StopParams, TabParams, ThreadParams,
    UpdateParams,
};
use crate::model::Thread;
use crate::moves::{Chats, Folder, OfMove, TakeInParams};
use crate::providers::{Preferences, ProviderStatus};

/// Calls whose request is the chat they're of.
macro_rules! of_thread {
    ($($request:ident),*) => {$(
        impl From<ThreadParams> for pb::$request {
            fn from(params: ThreadParams) -> Self {
                pb::$request { thread_id: params.thread_id.0 }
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

/// Calls whose request is a turn of a chat.
macro_rules! of_run {
    ($($request:ident),*) => {$(
        impl From<RunParams> for pb::$request {
            fn from(params: RunParams) -> Self {
                pb::$request { thread_id: params.thread_id.0, run_id: params.run_id.0 }
            }
        }
    )*};
}

of_run!(
    GetFilesBackRequest,
    RemoveQueuedRequest,
    SendQueuedNowRequest
);

/// Calls that ask nothing.
macro_rules! asking_nothing {
    ($($request:ident),*) => {$(
        impl From<Empty> for pb::$request {
            fn from(_: Empty) -> Self {
                pb::$request {}
            }
        }
    )*};
}

asking_nothing!(ShutdownRequest, GetHostStatusRequest, ReloadMachineRequest);

/// Calls answered with nothing but that they were done.
macro_rules! answered_empty {
    ($($response:ident),*) => {$(
        impl TryFrom<pb::$response> for Answer<Empty> {
            type Error = Invalid;

            fn try_from(_: pb::$response) -> Result<Self, Invalid> {
                Ok(Answer::of(Empty {}))
            }
        }
    )*};
}

answered_empty!(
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

impl TryFrom<pb::GetHostStatusResponse> for Answer<HostStatus> {
    type Error = Invalid;

    fn try_from(wire: pb::GetHostStatusResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(HostStatus {
            release: wire.release,
            version: wire.version,
            pid: wire.pid,
            busy: wire.busy,
        }))
    }
}

impl From<Preferences> for pb::SetPreferencesRequest {
    fn from(preferences: Preferences) -> Self {
        pb::SetPreferencesRequest { preferences: Some(preferences.into()) }
    }
}

impl From<StatusParams> for pb::ListProvidersRequest {
    fn from(params: StatusParams) -> Self {
        pb::ListProvidersRequest { refresh: params.refresh }
    }
}

impl TryFrom<pb::ListProvidersResponse> for Answer<Vec<ProviderStatus>> {
    type Error = Invalid;

    fn try_from(wire: pb::ListProvidersResponse) -> Result<Self, Invalid> {
        let providers = wire.providers.into_iter().map(TryInto::try_into);
        Ok(Answer::of(providers.collect::<Result<_, _>>()?))
    }
}

impl From<CatalogParams> for pb::GetCatalogRequest {
    fn from(params: CatalogParams) -> Self {
        pb::GetCatalogRequest {
            provider: params.provider,
            cwd: params.cwd,
            commands: params.commands.unwrap_or(true),
        }
    }
}

impl TryFrom<pb::GetCatalogResponse> for Answer<Catalog> {
    type Error = Invalid;

    fn try_from(wire: pb::GetCatalogResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(required(wire.catalog, "catalog")?.try_into()?))
    }
}

impl From<CreateParams> for pb::CreateThreadRequest {
    fn from(params: CreateParams) -> Self {
        pb::CreateThreadRequest {
            cwd: params.cwd,
            provider: params.provider,
            model: params.model,
            effort: number(params.effort),
            fast: params.fast,
            permission: number(params.permission),
            plan: params.plan,
            context_window: params.context_window,
            brief: number(params.brief),
            additional_directories: params.additional_directories,
            agent: params.agent,
        }
    }
}

macro_rules! thread_answer {
    ($($response:ident),*) => {$(
        impl TryFrom<pb::$response> for Answer<Thread> {
            type Error = Invalid;
            fn try_from(wire: pb::$response) -> Result<Self, Invalid> {
                Ok(Answer { value: required(wire.thread, "thread")?.try_into()?, told: wire.told })
            }
        }
    )*};
}
thread_answer!(CreateThreadResponse, ForkThreadResponse);

impl From<OpenParams> for pb::OpenThreadRequest {
    fn from(params: OpenParams) -> Self {
        pb::OpenThreadRequest {
            thread_id: params.thread_id.0,
            since_seq: params.since_seq,
        }
    }
}

impl From<HistoryParams> for pb::GetThreadHistoryRequest {
    fn from(params: HistoryParams) -> Self {
        pb::GetThreadHistoryRequest {
            thread_id: params.thread_id.0,
            before: params.before.map(|run| run.0),
            runs: params.runs,
        }
    }
}

impl TryFrom<pb::GetThreadHistoryResponse> for Answer<Rows> {
    type Error = Invalid;

    fn try_from(wire: pb::GetThreadHistoryResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(required(wire.rows, "rows")?.try_into()?))
    }
}

impl From<UpdateParams> for pb::UpdateThreadRequest {
    fn from(params: UpdateParams) -> Self {
        pb::UpdateThreadRequest {
            thread_id: params.thread_id.0,
            title: params.title,
            model: params.model.map(|model| pb::ModelChoice { model }),
            effort: params.effort.map(|effort| pb::EffortChoice {
                effort: number(effort),
            }),
            fast: params.fast,
            permission: params
                .permission
                .map(|mode| pb::ModeChoice { mode: number(mode) }),
            plan: params.plan,
            context_window: params
                .context_window
                .map(|context_window| pb::ContextWindowChoice { context_window }),
        }
    }
}

impl TryFrom<pb::UpdateThreadResponse> for Answer<Thread> {
    type Error = Invalid;

    fn try_from(wire: pb::UpdateThreadResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(required(wire.thread, "thread")?.try_into()?))
    }
}

impl From<TabParams> for pb::SetThreadTabRequest {
    fn from(params: TabParams) -> Self {
        pb::SetThreadTabRequest {
            thread_id: params.thread_id.0,
            open: params.open,
        }
    }
}

impl TryFrom<pb::SetThreadTabResponse> for Answer<Empty> {
    type Error = Invalid;

    fn try_from(wire: pb::SetThreadTabResponse) -> Result<Self, Invalid> {
        Ok(Answer {
            value: Empty {},
            told: wire.told,
        })
    }
}

impl TryFrom<pb::GetFilesBackResponse> for Answer<FilesBackAnswer> {
    type Error = Invalid;

    fn try_from(wire: pb::GetFilesBackResponse) -> Result<Self, Invalid> {
        let files_back = wire.files_back.map(|back| FilesBack {
            files: back.files,
            insertions: back.insertions,
            deletions: back.deletions,
            blocked: back.blocked,
        });
        Ok(Answer::of(FilesBackAnswer { files_back }))
    }
}

impl From<crate::methods::RewindParams> for pb::RewindThreadRequest {
    fn from(params: crate::methods::RewindParams) -> Self {
        pb::RewindThreadRequest {
            thread_id: params.thread_id.0,
            run_id: params.run_id.0,
            restore_files: params.restore_files,
        }
    }
}

impl TryFrom<pb::RewindThreadResponse> for Answer<Rewound> {
    type Error = Invalid;

    fn try_from(wire: pb::RewindThreadResponse) -> Result<Self, Invalid> {
        let prompt = required(wire.prompt, "prompt")?.into();
        Ok(Answer::of(Rewound { prompt }))
    }
}

impl From<SendParams> for pb::SendTurnRequest {
    fn from(params: SendParams) -> Self {
        pb::SendTurnRequest {
            thread_id: params.thread_id.0,
            prompt: Some(params.prompt.into()),
            delivery: params.delivery.number(),
        }
    }
}

impl TryFrom<pb::SendTurnResponse> for Answer<Sent> {
    type Error = Invalid;

    fn try_from(wire: pb::SendTurnResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(Sent {
            run_id: RunId(wire.run_id),
            delivered: said(wire.delivered, "delivered")?,
        }))
    }
}

impl From<StopParams> for pb::StopTurnRequest {
    fn from(params: StopParams) -> Self {
        pb::StopTurnRequest {
            thread_id: params.thread_id.0,
            force: params.force,
        }
    }
}

impl TryFrom<pb::CompactThreadResponse> for Answer<Compacting> {
    type Error = Invalid;

    fn try_from(wire: pb::CompactThreadResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(Compacting {
            run_id: RunId(wire.run_id),
        }))
    }
}

impl From<EditParams> for pb::EditQueuedRequest {
    fn from(params: EditParams) -> Self {
        pb::EditQueuedRequest {
            thread_id: params.thread_id.0,
            run_id: params.run_id.0,
            text: params.text,
            attachments: params.attachments.into_iter().map(Into::into).collect(),
        }
    }
}

impl TryFrom<pb::SendQueuedNowResponse> for Answer<SentNow> {
    type Error = Invalid;

    fn try_from(wire: pb::SendQueuedNowResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(SentNow {
            delivered: said(wire.delivered, "delivered")?,
        }))
    }
}

impl From<RespondParams> for pb::RespondToRequestRequest {
    fn from(params: RespondParams) -> Self {
        pb::RespondToRequestRequest {
            thread_id: params.thread_id.0,
            request_id: params.request_id.0,
            response: Some(params.response.into()),
        }
    }
}

impl From<LaunchParams> for pb::LaunchCliChatRequest {
    fn from(params: LaunchParams) -> Self {
        pb::LaunchCliChatRequest {
            provider: params.provider,
            chat: params.chat.0,
            cwd: params.cwd,
        }
    }
}

impl TryFrom<pb::LaunchCliChatResponse> for Answer<Launch> {
    type Error = Invalid;

    fn try_from(wire: pb::LaunchCliChatResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(match required(wire.launch, "launch")? {
            WireLaunch::Ready(ready) => Launch::Ready {
                program: ready.program,
                args: ready.args,
                env: ready.env.into_iter().collect(),
            },
            WireLaunch::Refused(message) => Launch::Refused { message },
        }))
    }
}

impl From<ReportParams> for pb::ReportCliChatRequest {
    fn from(params: ReportParams) -> Self {
        pb::ReportCliChatRequest {
            provider: params.provider,
            chat: params.chat.0,
            event: params.event,
            payload: Some(to_wire(params.payload)),
        }
    }
}

impl TryFrom<pb::ReportCliChatResponse> for Answer<Reported> {
    type Error = Invalid;

    fn try_from(wire: pb::ReportCliChatResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(Reported {
            output: wire.output,
        }))
    }
}

impl From<AskParams> for pb::AskCliChatRequest {
    fn from(params: AskParams) -> Self {
        pb::AskCliChatRequest {
            chat: params.chat.0,
            text: params.text,
        }
    }
}

impl From<SetupParams> for pb::SetUpCliRequest {
    fn from(params: SetupParams) -> Self {
        pb::SetUpCliRequest {
            provider: params.provider,
            on: params.on,
        }
    }
}

impl From<ForgetParams> for pb::ForgetCliChatRequest {
    fn from(params: ForgetParams) -> Self {
        pb::ForgetCliChatRequest {
            chat: params.chat.0,
        }
    }
}

impl From<ForgetParams> for pb::CloseCliChatRequest {
    fn from(params: ForgetParams) -> Self {
        pb::CloseCliChatRequest {
            chat: params.chat.0,
        }
    }
}

impl From<CliOpenParams> for pb::OpenCliChatRequest {
    fn from(params: CliOpenParams) -> Self {
        pb::OpenCliChatRequest {
            chat: params.chat.0,
            resume: params.resume,
        }
    }
}

impl From<OfMove> for pb::ReleaseHoldRequest {
    fn from(params: OfMove) -> Self {
        pb::ReleaseHoldRequest {
            r#move: params.r#move,
        }
    }
}

impl From<Folder> for pb::ListMoveChatsRequest {
    fn from(folder: Folder) -> Self {
        pb::ListMoveChatsRequest { cwd: folder.cwd }
    }
}

impl From<Folder> for pb::ForgetChatsRequest {
    fn from(folder: Folder) -> Self {
        pb::ForgetChatsRequest { cwd: folder.cwd }
    }
}

impl TryFrom<pb::ListMoveChatsResponse> for Answer<Chats> {
    type Error = Invalid;

    fn try_from(wire: pb::ListMoveChatsResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(Chats {
            chats: wire.chats.into_iter().map(Into::into).collect(),
        }))
    }
}

impl From<TakeInParams> for pb::TakeInRequest {
    fn from(params: TakeInParams) -> Self {
        pb::TakeInRequest {
            arrival: Some(params.arrival.into()),
            piece: Some(params.piece.into()),
        }
    }
}
