//! The stand-in's services: `koyo.chat.v1`'s three, sized as the host's are. Each call is answered
//! as the test says, by its name in the schema; the session and the follows are the stand-in's
//! own.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures::channel::mpsc::unbounded;
use futures::{Stream, StreamExt as _, stream};
use koyo_proto::chat::v1 as pb;
use koyo_proto::chat::v1::chat_service_server::{ChatService, ChatServiceServer};
use koyo_proto::chat::v1::cli_chat_service_server::{CliChatService, CliChatServiceServer};
use koyo_proto::chat::v1::move_service_server::{MoveService, MoveServiceServer};
use koyo_rpc::call::converted;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tonic::service::Routes;
use tonic::{Request, Response, Status, Streaming};

use super::{Call, Reply, Shared};
use crate::cli::{
    AskParams, CliOpenParams, ForgetParams, Launch, LaunchParams, ReportParams, Reported,
    SetupParams,
};
use crate::client::{MAX_ANSWER, MAX_CALL, SESSION_HEADER};
use crate::convert::failure::refusal;
use crate::convert::served::{created, providers, tab_set};
use crate::methods::{
    Catalog, CatalogParams, Compacting, CreateParams, EditParams, Empty, FilesBackAnswer,
    HistoryParams, HostStatus, OpenParams, RespondParams, Rewound, Rows, RunParams, Seen, SendParams,
    Sent, SentNow, StatusParams, StopParams, TabParams, ThreadParams, ThreadSnapshot, UpdateParams,
    named,
};
use crate::model::{Attachment, Thread, ThreadSummary};
use crate::moves::{Chats, Folder, Handed, Holding, OfMove, TakeInParams};
use crate::providers::{Preferences, ProviderStatus};
use crate::{ATTACHMENT_PIECE_BYTES, HOST_VERSION};

/// A server stream's messages.
type Messages<M> = Pin<Box<dyn Stream<Item = Result<M, Status>> + Send>>;

/// What the stand-in serves with, while the stand-in lasts.
#[derive(Clone)]
pub(super) struct Served {
    shared: Weak<Shared>,
}

/// The services of `koyo.chat.v1`, served by the stand-in.
pub(super) fn routes(shared: &Weak<Shared>) -> Routes {
    let served = Served {
        shared: Weak::clone(shared),
    };
    Routes::default()
        .add_service(
            ChatServiceServer::new(served.clone())
                .max_decoding_message_size(MAX_CALL)
                .max_encoding_message_size(MAX_ANSWER),
        )
        .add_service(
            CliChatServiceServer::new(served.clone())
                .max_decoding_message_size(MAX_CALL)
                .max_encoding_message_size(MAX_ANSWER),
        )
        .add_service(
            MoveServiceServer::new(served)
                .max_decoding_message_size(MAX_CALL)
                .max_encoding_message_size(MAX_ANSWER),
        )
}

impl Served {
    /// The stand-in, unless it's gone.
    fn shared(&self) -> Result<Arc<Shared>, Status> {
        (self.shared.upgrade()).ok_or_else(|| Status::unavailable("the stand-in is gone"))
    }

    /// What the test answers the call `method` with `params`, asked where waiting is fine, with
    /// the changes it says happened first told.
    async fn ask<P: Serialize>(&self, method: &'static str, params: &P) -> Result<Value, Status> {
        let call = Call {
            method,
            params: serde_json::to_value(params)
                .map_err(|error| Status::internal(error.to_string()))?,
        };
        let shared = self.shared()?;
        shared.asked.lock().push(call.clone());
        let answering = Arc::clone(&shared);
        let reply: Reply = tokio::task::spawn_blocking(move || (answering.answer)(&call))
            .await
            .map_err(|error| Status::internal(error.to_string()))?;
        for event in reply.events {
            shared.tell(event);
        }
        reply.result.map_err(|failure| refusal(&failure))
    }

    /// What the test answers, read as `R`.
    async fn answer<P: Serialize, R: DeserializeOwned>(
        &self,
        method: &'static str,
        params: &P,
    ) -> Result<R, Status> {
        let value = self.ask(method, params).await?;
        serde_json::from_value(value).map_err(|error| Status::internal(error.to_string()))
    }

    /// What the test answers, read as `R` where it reads, else `or`.
    async fn answer_or<P: Serialize, R: DeserializeOwned>(
        &self,
        method: &'static str,
        params: &P,
        or: R,
    ) -> Result<R, Status> {
        let value = self.ask(method, params).await?;
        Ok(serde_json::from_value(value).unwrap_or(or))
    }

    /// How many changes the follows of the session `request` names were told.
    fn told<T>(&self, request: &Request<T>) -> Result<u64, Status> {
        let shared = self.shared()?;
        let told = session_of(request)
            .and_then(|session| shared.told.lock().get(&session).copied())
            .unwrap_or(0);
        Ok(told)
    }
}

/// The session `request` names.
fn session_of<T>(request: &Request<T>) -> Option<String> {
    (request.metadata().get(SESSION_HEADER))
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// A service of the stand-in: its own calls as written, and each call of one request and one
/// answer answered as the test says, by its name (`methods::named`).
macro_rules! served {
    ($service:ident { $($own:tt)* } $($method:ident($request:ident -> $response:ident): $params:ty => $result:ty;)*) => {
        #[tonic::async_trait]
        impl $service for Served {
            $($own)*
            $(
                async fn $method(
                    &self,
                    request: Request<pb::$request>,
                ) -> Result<Response<pb::$response>, Status> {
                    let params: $params = converted(request.into_inner())?;
                    let result: $result = self.answer(named(stringify!($request)), &params).await?;
                    Ok(Response::new(result.into()))
                }
            )*
        }
    };
}

served! {
ChatService {
    type OpenSessionStream = Messages<pb::OpenSessionResponse>;
    type FollowThreadsStream = Messages<pb::FollowThreadsResponse>;
    type OpenThreadStream = Messages<pb::OpenThreadResponse>;
    type ReadAttachmentStream = Messages<pb::ReadAttachmentResponse>;
    type ReadThumbnailsStream = Messages<pb::ReadThumbnailsResponse>;

    async fn open_session(
        &self,
        _: Request<pb::OpenSessionRequest>,
    ) -> Result<Response<Self::OpenSessionStream>, Status> {
        let shared = self.shared()?;
        let number = shared.next_session.fetch_add(1, Ordering::Relaxed);
        let welcome = pb::OpenSessionResponse {
            kind: Some(pb::open_session_response::Kind::Welcome(pb::Welcome {
                session: format!("s{number}"),
            })),
        };
        let (sender, kept) = unbounded();
        shared.sessions.lock().push(sender);
        Ok(Response::new(Box::pin(stream::once(async move { Ok(welcome) }).chain(kept))))
    }

    async fn get_host_status(
        &self,
        _: Request<pb::GetHostStatusRequest>,
    ) -> Result<Response<pb::GetHostStatusResponse>, Status> {
        let idle = HostStatus {
            release: env!("CARGO_PKG_VERSION").to_owned(),
            version: HOST_VERSION,
            pid: 4242,
            busy: false,
        };
        let status = self.answer_or("GetHostStatus", &Empty {}, idle).await?;
        Ok(Response::new(status.into()))
    }

    async fn get_acting_window(
        &self,
        request: Request<pb::GetActingWindowRequest>,
    ) -> Result<Response<pb::GetActingWindowResponse>, Status> {
        use pb::get_acting_window_request::Chat;
        let asked = request.into_inner();
        let chat = match asked.chat {
            Some(Chat::ThreadId(id)) => json!({ "threadId": id }),
            Some(Chat::CliChatId(id)) => json!({ "cliChatId": id }),
            None => return Err(Status::invalid_argument("the call names no chat")),
        };
        let params = json!({ "container": asked.container, "chat": chat });
        let acting: Acting = self.answer("GetActingWindow", &params).await?;
        let device = (0..acting.device.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(acting.device.get(at..at + 2).unwrap_or("x"), 16))
            .collect::<Result<Vec<u8>, _>>()
            .map_err(|error| Status::internal(format!("the test's device: {error}")))?;
        Ok(Response::new(pb::GetActingWindowResponse {
            device: device.into(),
        }))
    }

    async fn list_providers(
        &self,
        request: Request<pb::ListProvidersRequest>,
    ) -> Result<Response<pb::ListProvidersResponse>, Status> {
        let params = StatusParams::from(request.into_inner());
        let listed: Vec<ProviderStatus> = self.answer_or("ListProviders", &params, Vec::new()).await?;
        Ok(Response::new(providers(listed)))
    }

    async fn follow_threads(
        &self,
        request: Request<pb::FollowThreadsRequest>,
    ) -> Result<Response<Self::FollowThreadsStream>, Status> {
        let session = session_of(&request);
        let summaries: Vec<ThreadSummary> =
            self.answer_or("FollowThreads", &Empty {}, Vec::new()).await?;
        let (sender, told) = unbounded();
        let now = pb::FollowThreadsResponse {
            kind: Some(pb::follow_threads_response::Kind::Threads(pb::Threads {
                summaries: summaries.into_iter().map(Into::into).collect(),
                cli_chats: Vec::new(),
                held: Vec::new(),
            })),
        };
        self.shared()?.following.lock().push((session, sender));
        Ok(Response::new(Box::pin(stream::once(async move { Ok(now) }).chain(told))))
    }

    async fn create_thread(
        &self,
        request: Request<pb::CreateThreadRequest>,
    ) -> Result<Response<pb::CreateThreadResponse>, Status> {
        let params: CreateParams = converted(request.get_ref().clone())?;
        let thread: Thread = self.answer("CreateThread", &params).await?;
        Ok(Response::new(created(thread, self.told(&request)?)))
    }

    async fn open_thread(
        &self,
        request: Request<pb::OpenThreadRequest>,
    ) -> Result<Response<Self::OpenThreadStream>, Status> {
        let params = OpenParams::from(request.into_inner());
        let snapshot: ThreadSnapshot = self.answer("OpenThread", &params).await?;
        let (sender, told) = unbounded();
        self.shared()?.opened.lock().push((params.thread_id, sender));
        let first = pb::OpenThreadResponse {
            kind: Some(pb::open_thread_response::Kind::Snapshot(snapshot.into())),
        };
        Ok(Response::new(Box::pin(stream::once(async move { Ok(first) }).chain(told))))
    }

    async fn set_thread_tab(
        &self,
        request: Request<pb::SetThreadTabRequest>,
    ) -> Result<Response<pb::SetThreadTabResponse>, Status> {
        let params = TabParams::from(request.get_ref().clone());
        let _: Value = self.answer("SetThreadTab", &params).await?;
        Ok(Response::new(tab_set(self.told(&request)?)))
    }

    async fn shutdown(
        &self,
        _: Request<pb::ShutdownRequest>,
    ) -> Result<Response<pb::ShutdownResponse>, Status> {
        let _: Value = self.ask("Shutdown", &Empty {}).await?;
        let shared = self.shared()?;
        tokio::task::spawn_blocking(move || shared.stop());
        Ok(Response::new(pb::ShutdownResponse {}))
    }

    async fn write_attachment(
        &self,
        request: Request<Streaming<pb::WriteAttachmentRequest>>,
    ) -> Result<Response<pb::WriteAttachmentResponse>, Status> {
        let mut pieces = request.into_inner();
        let (mut sizes, mut data) = (Vec::new(), Vec::new());
        while let Some(piece) = pieces.message().await? {
            sizes.push(piece.data.len());
            data.extend_from_slice(&piece.data);
            if let Some(end) = piece.end {
                let written = json!({
                    "name": end.name, "mime": end.mime, "pieces": sizes, "data": STANDARD.encode(&data),
                });
                let attachment: Attachment = self.answer("WriteAttachment", &written).await?;
                return Ok(Response::new(pb::WriteAttachmentResponse {
                    attachment: Some(attachment.into()),
                }));
            }
        }
        Err(Status::invalid_argument("the file ended before its last piece"))
    }

    async fn list_thread_pictures(
        &self,
        request: Request<pb::ListThreadPicturesRequest>,
    ) -> Result<Response<pb::ListThreadPicturesResponse>, Status> {
        let asked = json!({ "threadId": request.into_inner().thread_id });
        let pictures: Vec<Attachment> =
            self.answer_or("ListThreadPictures", &asked, Vec::new()).await?;
        Ok(Response::new(pb::ListThreadPicturesResponse {
            pictures: pictures.into_iter().map(Into::into).collect(),
        }))
    }

    async fn read_attachment(
        &self,
        request: Request<pb::ReadAttachmentRequest>,
    ) -> Result<Response<Self::ReadAttachmentStream>, Status> {
        let pb::ReadAttachmentRequest { file, rendition } = request.into_inner();
        let asked = json!({ "file": file, "rendition": rendition });
        let read: Read = self.answer("ReadAttachment", &asked).await?;
        let bytes = (STANDARD.decode(read.data)).map_err(|error| Status::internal(error.to_string()))?;
        let pieces: Vec<_> = (bytes.chunks(ATTACHMENT_PIECE_BYTES))
            .map(|piece| Ok(pb::ReadAttachmentResponse { data: piece.to_vec().into() }))
            .collect();
        Ok(Response::new(Box::pin(stream::iter(pieces))))
    }

    async fn read_thumbnails(
        &self,
        request: Request<pb::ReadThumbnailsRequest>,
    ) -> Result<Response<Self::ReadThumbnailsStream>, Status> {
        let files = request.into_inner().files;
        let read: HashMap<String, String> =
            self.answer("ReadThumbnails", &json!({ "files": files })).await?;
        let pictures = files.into_iter().filter_map(|file| {
            let data = STANDARD.decode(read.get(&file)?).ok()?;
            Some(Ok(pb::ReadThumbnailsResponse { file, data: data.into() }))
        });
        let pictures: Vec<_> = pictures.collect();
        Ok(Response::new(Box::pin(tokio_stream::iter(pictures))))
    }

}
        set_preferences(SetPreferencesRequest -> SetPreferencesResponse): Preferences => Empty;
        reload_machine(ReloadMachineRequest -> ReloadMachineResponse): Empty => Empty;
        get_catalog(GetCatalogRequest -> GetCatalogResponse): CatalogParams => Catalog;
        get_thread_history(GetThreadHistoryRequest -> GetThreadHistoryResponse): HistoryParams => Rows;
        update_thread(UpdateThreadRequest -> UpdateThreadResponse): UpdateParams => Thread;
        mark_thread_read(MarkThreadReadRequest -> MarkThreadReadResponse): ThreadParams => Seen;
        delete_thread(DeleteThreadRequest -> DeleteThreadResponse): ThreadParams => Empty;
        fork_thread(ForkThreadRequest -> ForkThreadResponse): ThreadParams => Thread;
        get_files_back(GetFilesBackRequest -> GetFilesBackResponse): RunParams => FilesBackAnswer;
        rewind_thread(RewindThreadRequest -> RewindThreadResponse): crate::methods::RewindParams => Rewound;
        send_turn(SendTurnRequest -> SendTurnResponse): SendParams => Sent;
        stop_turn(StopTurnRequest -> StopTurnResponse): StopParams => Empty;
        compact_thread(CompactThreadRequest -> CompactThreadResponse): ThreadParams => Compacting;
        remove_queued(RemoveQueuedRequest -> RemoveQueuedResponse): RunParams => Empty;
        edit_queued(EditQueuedRequest -> EditQueuedResponse): EditParams => Empty;
        send_queued_now(SendQueuedNowRequest -> SendQueuedNowResponse): RunParams => SentNow;
        resume_queue(ResumeQueueRequest -> ResumeQueueResponse): ThreadParams => Empty;
        respond_to_request(RespondToRequestRequest -> RespondToRequestResponse): RespondParams => Empty;
}

served! {
CliChatService {}
        launch_cli_chat(LaunchCliChatRequest -> LaunchCliChatResponse): LaunchParams => Launch;
        report_cli_chat(ReportCliChatRequest -> ReportCliChatResponse): ReportParams => Reported;
        set_up_cli(SetUpCliRequest -> SetUpCliResponse): SetupParams => Empty;
        ask_cli_chat(AskCliChatRequest -> AskCliChatResponse): AskParams => Empty;
        forget_cli_chat(ForgetCliChatRequest -> ForgetCliChatResponse): ForgetParams => Empty;
        open_cli_chat(OpenCliChatRequest -> OpenCliChatResponse): CliOpenParams => Empty;
        close_cli_chat(CloseCliChatRequest -> CloseCliChatResponse): ForgetParams => Empty;
}

/// The device whose window acts for a chat, as the test answers it: its key in hex.
#[derive(serde::Deserialize)]
struct Acting {
    device: String,
}

/// A file read back, as the test answers it: its bytes, in base64.
#[derive(serde::Deserialize)]
struct Read {
    data: String,
}

/// Whether a hold was taken, as the test answers a move's hold.
#[derive(serde::Deserialize)]
struct Held {
    held: bool,
}

/// The next piece of a hand-over, as the test answers it; none after the last.
#[derive(serde::Deserialize)]
struct HandedOver {
    piece: Option<Handed>,
}

served! {
MoveService {
    type HoldFolderStream = Messages<pb::HoldFolderResponse>;
    type HandOverStream = Messages<pb::HandOverResponse>;

    async fn hold_folder(
        &self,
        request: Request<pb::HoldFolderRequest>,
    ) -> Result<Response<Self::HoldFolderStream>, Status> {
        let holding = Holding::from(request.into_inner());
        let held: Held = self.answer("HoldFolder", &holding).await?;
        let said = pb::HoldFolderResponse {
            kind: Some(pb::hold_folder_response::Kind::Held(held.held)),
        };
        Ok(Response::new(Box::pin(stream::once(async move { Ok(said) }))))
    }

    async fn hand_over(
        &self,
        request: Request<pb::HandOverRequest>,
    ) -> Result<Response<Self::HandOverStream>, Status> {
        let holding = Holding::from(request.into_inner());
        let mut pieces = Vec::new();
        loop {
            let next: HandedOver = self.answer("HandOver", &holding).await?;
            let Some(piece) = next.piece else { break };
            pieces.push(Ok(pb::HandOverResponse {
                piece: Some(piece.into()),
            }));
        }
        Ok(Response::new(Box::pin(stream::iter(pieces))))
    }

}
        release_hold(ReleaseHoldRequest -> ReleaseHoldResponse): OfMove => Empty;
        list_move_chats(ListMoveChatsRequest -> ListMoveChatsResponse): Folder => Chats;
        take_in(TakeInRequest -> TakeInResponse): TakeInParams => Empty;
        forget_chats(ForgetChatsRequest -> ForgetChatsResponse): Folder => Empty;
}
