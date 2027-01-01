//! What a client asks of the host (`docs/chat.md` 4.3): each call of `proto/koyo/chat/v1` that
//! a client makes as one request and one answer, with the shape of what it asks and of what it's
//! answered, as values of the host's own. A call is made on a connection (`Client::call`), or in
//! a session's order (`Session::ordered`). What streams, the chats followed and opened, a file's
//! pieces and a move's hold and hand-over, is the client's and the session's own.

use std::time::Duration;

use koyo_proto::chat::v1 as pb;
use serde::{Deserialize, Deserializer, Serialize};

use super::cli::{
    AskParams, CliOpenParams, ForgetParams, Launch, LaunchParams, ReportParams, Reported,
    SetupParams,
};
use super::ids::{RequestId, RunId, ThreadId};
use super::model::{Attachment, Beside, Brief, Effort, Item, Mode, Prompt, Run, Thread};
use super::moves::{Chats, Folder, OfMove, TakeInParams};
pub use super::providers::{
    Account, AntigravityAuthMethod, AntigravityProfileConfig, ChatViewStatus, Machine,
    Preferences, ProviderCapabilities, ProviderState, ProviderStatus,
};
use super::requests::{Request, Response};
pub use super::seen::Seen;
use crate::client::{Answer, Client, ClientError};

/// A call of the host's that a client makes as one request and one answer: the shape of what it
/// asks and of what it's answered.
pub trait Method: 'static {
    type Params: Clone + Send + Serialize + 'static;
    type Result: Send + 'static;

    /// Its name in the schema, as `MarkThreadRead`.
    const NAME: &'static str;

    /// Asks it of the host `client` reaches, which must answer within `timeout`, and waits for
    /// the answer.
    fn call(
        client: &Client,
        params: Self::Params,
        timeout: Duration,
    ) -> Result<Answer<Self::Result>, ClientError>;
}

/// The name in the schema of the call whose request message is called `request`, as
/// `MarkThreadRead` of `MarkThreadReadRequest`.
pub const fn named(request: &'static str) -> &'static str {
    request.split_at(request.len() - "Request".len()).0
}

macro_rules! methods {
    ($(
        $(#[$doc:meta])*
        $method:ident($params:ty) -> $result:ty = $service:ident.$rpc:ident($request:ident);
    )*) => {
        $(
            $(#[$doc])*
            pub enum $method {}

            impl Method for $method {
                type Params = $params;
                type Result = $result;

                const NAME: &'static str = named(stringify!($request));

                fn call(
                    client: &Client,
                    params: $params,
                    timeout: Duration,
                ) -> Result<Answer<$result>, ClientError> {
                    let request = pb::$request::from(params);
                    client.unary(request, timeout, |mut rpcs, request| async move {
                        rpcs.$service.$rpc(request).await
                    })
                }
            }
        )*
    };
}

methods! {
    /// Stops the host once it has answered.
    Shutdown(Empty) -> Empty = chat.shutdown(ShutdownRequest);
    /// The host's build, and whether it's busy.
    GetHostStatus(Empty) -> HostStatus = chat.get_host_status(GetHostStatusRequest);
    /// The person's preferences for the agents, from any client of theirs.
    PreferencesSet(Preferences) -> Empty = chat.set_preferences(SetPreferencesRequest);
    /// Has the host read its `machine.json` again, which only someone on the machine writes.
    MachineReload(Empty) -> Empty = chat.reload_machine(ReloadMachineRequest);
    ProvidersStatus(StatusParams) -> Vec<ProviderStatus> = chat.list_providers(ListProvidersRequest);
    GetCatalog(CatalogParams) -> Catalog = chat.get_catalog(GetCatalogRequest);
    /// Makes a chat; the answer says how many changes the session's follow of the chats was
    /// told before it.
    ThreadsCreate(CreateParams) -> Thread = chat.create_thread(CreateThreadRequest);
    ThreadsHistory(HistoryParams) -> Rows = chat.get_thread_history(GetThreadHistoryRequest);
    ThreadsPictures(ThreadParams) -> Vec<Attachment> = chat.list_thread_pictures(ListThreadPicturesRequest);
    ThreadsUpdate(UpdateParams) -> Thread = chat.update_thread(UpdateThreadRequest);
    /// Whether a tab shows the thread; closing stops its live work.
    ThreadsTab(TabParams) -> Empty = chat.set_thread_tab(SetThreadTabRequest);
    /// The person has seen the thread; the answer says since when they hadn't.
    ThreadsRead(ThreadParams) -> Seen = chat.mark_thread_read(MarkThreadReadRequest);
    ThreadsDelete(ThreadParams) -> Empty = chat.delete_thread(DeleteThreadRequest);
    ThreadsFork(ThreadParams) -> Thread = chat.fork_thread(ForkThreadRequest);
    /// What going back to before run `run_id` could do to the files; none when nothing.
    ThreadsFilesBack(RunParams) -> FilesBackAnswer = chat.get_files_back(GetFilesBackRequest);
    /// Goes back to before run `run_id`, the files too if asked, and says what the person said
    /// then.
    ThreadsRewind(RewindParams) -> Rewound = chat.rewind_thread(RewindThreadRequest);
    TurnsSend(SendParams) -> Sent = chat.send_turn(SendTurnRequest);
    TurnsStop(StopParams) -> Empty = chat.stop_turn(StopTurnRequest);
    TurnsCompact(ThreadParams) -> Compacting = chat.compact_thread(CompactThreadRequest);
    QueueRemove(RunParams) -> Empty = chat.remove_queued(RemoveQueuedRequest);
    QueueEdit(EditParams) -> Empty = chat.edit_queued(EditQueuedRequest);
    QueueSendNow(RunParams) -> SentNow = chat.send_queued_now(SendQueuedNowRequest);
    /// Releases a held queue.
    QueueResume(ThreadParams) -> Empty = chat.resume_queue(ResumeQueueRequest);
    RequestsRespond(RespondParams) -> Empty = chat.respond_to_request(RespondToRequestRequest);
    /// What starts a chat's CLI, asked by `koyo cli-chat run`.
    CliLaunch(LaunchParams) -> Launch = cli.launch_cli_chat(LaunchCliChatRequest);
    /// What a chat's CLI said of itself, passed on by `koyo cli-chat report`.
    CliReport(ReportParams) -> Reported = cli.report_cli_chat(ReportCliChatRequest);
    /// What a chat was asked as it was opened, for its CLI to start with.
    CliAsk(AskParams) -> Empty = cli.ask_cli_chat(AskCliChatRequest);
    /// Sets Koyo up in a provider's own CLI, or takes it out.
    CliSetup(SetupParams) -> Empty = cli.set_up_cli(SetUpCliRequest);
    /// A CLI chat that can't come back.
    CliForget(ForgetParams) -> Empty = cli.forget_cli_chat(ForgetCliChatRequest);
    /// A pane of the app's shows a CLI chat.
    CliOpen(CliOpenParams) -> Empty = cli.open_cli_chat(OpenCliChatRequest);
    /// No pane of the app's shows a CLI chat any more.
    CliClose(ForgetParams) -> Empty = cli.close_cli_chat(CloseCliChatRequest);
    /// Ends a move's hold of a worktree's chats, or its wait for one.
    MoveRelease(OfMove) -> Empty = moves.release_hold(ReleaseHoldRequest);
    /// A worktree's chats, not subagents, each with whether it's at work: what a move of it
    /// takes, and waits for.
    MoveChats(Folder) -> Chats = moves.list_move_chats(ListMoveChatsRequest);
    /// Writes a piece another host handed over; refuses a chat this host has.
    MoveTakeIn(TakeInParams) -> Empty = moves.take_in(TakeInRequest);
    /// Deletes a worktree's chats, attachments, and conversation files, ending any move's hold.
    MoveForget(Folder) -> Empty = moves.forget_chats(ForgetChatsRequest);
}

/// What a client of the host is, as its session says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientKind {
    /// Koyo's app on a Mac, the one kind whose windows show chats.
    App,
    /// Koyo on a phone.
    Mobile,
    /// A service of Koyo's own (such as moving a worktree's chats).
    Koyo,
    /// Koyo's command line, as `koyo cli-chat run` starting a chat's CLI.
    Cli,
    Test,
}

/// The host's build, and whether it's busy (live run, waiting request, or open session).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStatus {
    /// The release of Koyo the host came with.
    pub release: String,
    /// Its build (`HOST_VERSION`).
    pub version: u32,
    pub pid: u32,
    pub busy: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empty {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusParams {
    pub refresh: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogParams {
    /// `None` is the host's first provider.
    pub provider: Option<String>,
    pub cwd: String,
    /// `Some(false)` asks for the models and defaults alone, which never start the provider in
    /// the folder; its commands are then what's known of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    /// What its row in a list says.
    pub name: String,
    /// What it goes by once it's chosen, which says what runs where `name` may not.
    pub label: String,
    /// The id of what it runs, where its own id is another name for it.
    #[serde(default)]
    pub runs: Option<String>,
    pub efforts: Vec<Effort>,
    pub fast: bool,
    pub auto: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context_windows: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub name: String,
    pub description: String,
    pub argument_hint: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub models: Vec<Model>,
    pub commands: Vec<Command>,
    /// The mode a chat that names none runs in, from the provider's settings.
    pub default_mode: Option<Mode>,
    /// The model a chat that names none runs on, from the provider's settings: a listed model's
    /// id, or what the settings name if none runs it. `None` when they name none, and the first
    /// model runs.
    #[serde(default)]
    pub default_model: Option<String>,
}

impl Catalog {
    /// The model of a chat that chose `id`: if it chose none, the one the provider's settings
    /// run, or else the first, which the provider recommends. One no longer listed has nothing to
    /// say of it.
    pub fn model(&self, id: Option<&str>) -> Option<&Model> {
        match id.or(self.default_model.as_deref()) {
            Some(id) => listed(&self.models, id),
            None => self.models.first(),
        }
    }

    /// The id of the model a chat that chose `id` runs on, listed or not: what `model` finds, or
    /// else what the chat or the provider's settings name.
    pub fn model_id<'a>(&'a self, id: Option<&'a str>) -> Option<&'a str> {
        let named = id.or(self.default_model.as_deref());
        (self.model(id).map(|model| model.id.as_str())).or(named)
    }
}

/// The model of `models` that goes by `id`: its own, or that of what it runs; and failing both,
/// that of what it runs with more context, as `claude-opus-5-5[1m]` is the CLI's word for one.
pub fn listed<'a>(models: &'a [Model], id: &str) -> Option<&'a Model> {
    let goes_by = |id: &str| {
        models
            .iter()
            .find(|m| m.id == id)
            .or_else(|| models.iter().find(|m| m.runs.as_deref() == Some(id)))
    };
    goes_by(id).or_else(|| {
        let (shorter, _) = id.split_once('[')?;
        goes_by(shorter)
    })
}

impl Model {
    /// The effort it runs at when asked for `wanted`: that one if it has it, or else the nearest
    /// below, or else the least it has. None if it has no efforts to choose.
    pub fn fitted(&self, wanted: Effort) -> Option<Effort> {
        let efforts = self.efforts.iter().copied();
        let below = efforts.clone().filter(|effort| *effort <= wanted).max();
        below.or_else(|| efforts.min())
    }

    /// Context windows offered when this model supports choosing between multiple sizes.
    pub fn selectable_context_windows(&self) -> &[u64] {
        if self.context_windows.len() > 1 { &self.context_windows } else { &[] }
    }

    /// The default context window when this model advertises multiple sizes.
    pub fn default_context_window(&self) -> Option<u64> {
        self.selectable_context_windows().first().copied()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateParams {
    pub cwd: String,
    /// `None` is the host's first provider.
    pub provider: Option<String>,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub fast: bool,
    pub permission: Option<Mode>,
    pub plan: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// What the thread is for, which its agent is briefed on: none for a chat.
    pub brief: Option<Brief>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_directories: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadParams {
    pub thread_id: ThreadId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindParams {
    pub thread_id: ThreadId,
    pub run_id: RunId,
    pub restore_files: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesBackAnswer {
    pub files_back: Option<FilesBack>,
}

/// What going back to a message would do to the files the chat changed since: the files, from the
/// chat's folder, and the lines; and what stands in the way of it, if anything does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesBack {
    pub files: Vec<String>,
    pub insertions: u64,
    pub deletions: u64,
    pub blocked: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rewound {
    pub prompt: Prompt,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenParams {
    pub thread_id: ThreadId,
    pub since_seq: Option<u64>,
}

/// Runs with their timeline entries and requests.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rows {
    pub runs: Vec<Run>,
    pub items: Vec<Item>,
    pub requests: Vec<Request>,
}

/// A thread with its latest runs' rows, or with the rows changed after `since_seq`. The rows
/// are written out rather than a flattened [`Rows`], which serde would buffer whole first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadSnapshot {
    pub thread: Thread,
    /// What its agent runs beside its turn.
    pub beside: Beside,
    pub runs: Vec<Run>,
    pub items: Vec<Item>,
    pub requests: Vec<Request>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryParams {
    pub thread_id: ThreadId,
    /// The page is the runs sent before this one, or the latest.
    pub before: Option<RunId>,
    pub runs: u32,
}

/// A change to a thread: a field left `None` stays as it is; `Some(None)` clears it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::option_option, reason = "absent keeps, null resets, value sets")]
pub struct UpdateParams {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "given")]
    pub model: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "given")]
    pub effort: Option<Option<Effort>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "given")]
    pub permission: Option<Option<Mode>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "given")]
    pub context_window: Option<Option<u64>>,
}

impl UpdateParams {
    /// What asks nothing of thread `id`, for what's to change to go over.
    pub fn of(thread_id: ThreadId) -> UpdateParams {
        UpdateParams {
            thread_id,
            title: None,
            model: None,
            effort: None,
            fast: None,
            permission: None,
            plan: None,
            context_window: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabParams {
    pub thread_id: ThreadId,
    /// A tab shows it now; `false` once none does.
    pub open: bool,
}

/// A field that's there, `null` included: absent is the default, `None`.
fn given<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// Starts a turn, or joins the running one.
    Auto,
    /// Waits for the running turn to end.
    Queue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendParams {
    pub thread_id: ThreadId,
    pub prompt: Prompt,
    pub delivery: Delivery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveredAs {
    Started,
    Queued,
    Steered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub run_id: RunId,
    pub delivered: DeliveredAs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StopParams {
    pub thread_id: ThreadId,
    /// Ends the agent's process rather than asking it to stop.
    pub force: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compacting {
    pub run_id: RunId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunParams {
    pub thread_id: ThreadId,
    pub run_id: RunId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditParams {
    pub thread_id: ThreadId,
    pub run_id: RunId,
    pub text: String,
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentNow {
    pub delivered: DeliveredAs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RespondParams {
    pub thread_id: ThreadId,
    pub request_id: RequestId,
    pub response: Response,
}
