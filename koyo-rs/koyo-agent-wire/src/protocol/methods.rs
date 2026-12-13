//! What the app asks of the host (`docs/chat.md` 4.3): each method with the shape of its
//! params and of its result, as `koyo-js/koyo-agent-host/src/protocol/methods.ts` has them.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use super::attachments::{Piece, ReadParams, WriteParams, Written};
use super::cli::{
    AskParams, ForgetParams, Launch, LaunchParams, ReportParams, Reported, SetupParams,
};
pub use super::hello::{ClientInfo, ClientKind, HelloParams, HelloResult};
use super::ids::{RequestId, RunId, ThreadId};
use super::model::{
    Attachment, Beside, Brief, Effort, Item, Mode, Prompt, Run, Thread, ThreadSummary,
};
use super::moves::{Chats, Folder, HandedOver, Held, Holding, OfMove, TakeInParams};
use super::pipes::{CliOpenParams, PipeId, PipeParams, RefuseParams, WindowParams};
pub use super::providers::{
    Account, AntigravityAuthMethod, AntigravityProfileConfig, ChatViewStatus, Machine,
    Preferences, ProviderCapabilities, ProviderState, ProviderStatus,
};
use super::requests::{Request, Response};

/// A method of the host's: its name, and the shapes of its params and its result.
pub trait Method {
    const NAME: &'static str;
    type Params: Serialize + DeserializeOwned;
    type Result: Serialize + DeserializeOwned;
}

macro_rules! methods {
    ($($(#[$doc:meta])* $name:literal => $method:ident($params:ty) -> $result:ty;)*) => {
        $(
            $(#[$doc])*
            pub enum $method {}

            impl Method for $method {
                const NAME: &'static str = $name;
                type Params = $params;
                type Result = $result;
            }
        )*

        /// The name of every method.
        pub const METHODS: &[&str] = &[$($name),*];
    };
}

methods! {
    /// Always answered. A client whose protocol differs may then only call `shutdown`.
    "hello" => Hello(HelloParams) -> HelloResult;
    "shutdown" => Shutdown(Empty) -> Empty;
    /// The person's preferences for the agents, from any client of theirs.
    "preferences.set" => PreferencesSet(Preferences) -> Empty;
    /// Has the host read its `machine.json` again, which only someone on the machine writes.
    "machine.reload" => MachineReload(Empty) -> Empty;
    "providers.status" => ProvidersStatus(StatusParams) -> Vec<ProviderStatus>;
    "catalog" => GetCatalog(CatalogParams) -> Catalog;
    /// Every thread as lists show it, then `thread.summary` for each change.
    "threads.watch" => ThreadsWatch(Empty) -> Vec<ThreadSummary>;
    "threads.create" => ThreadsCreate(CreateParams) -> Thread;
    /// The thread's latest runs, or what changed since `since_seq`, then its changes.
    "threads.open" => ThreadsOpen(OpenParams) -> ThreadSnapshot;
    "threads.history" => ThreadsHistory(HistoryParams) -> Rows;
    "threads.close" => ThreadsClose(ThreadParams) -> Empty;
    "threads.update" => ThreadsUpdate(UpdateParams) -> Thread;
    /// Whether a tab shows the thread. A chat no tab shows any more is stopped, which the answer
    /// doesn't wait for: its run as the person stops one, then its session, with what runs
    /// beside the turn. A subagent's thread is its parent's work.
    "threads.tab" => ThreadsTab(TabParams) -> Empty;
    /// The person has seen the thread.
    "threads.read" => ThreadsRead(ThreadParams) -> Empty;
    "threads.delete" => ThreadsDelete(ThreadParams) -> Empty;
    /// What going back to before run `run_id` could do to the files; none when nothing.
    "threads.filesBack" => ThreadsFilesBack(RunParams) -> FilesBackAnswer;
    /// Goes back to before run `run_id`, the files too if asked, and says what the person said
    /// then.
    "threads.rewind" => ThreadsRewind(RewindParams) -> Rewound;
    "turns.send" => TurnsSend(SendParams) -> Sent;
    "turns.stop" => TurnsStop(StopParams) -> Empty;
    "turns.compact" => TurnsCompact(ThreadParams) -> Compacting;
    "queue.remove" => QueueRemove(RunParams) -> Empty;
    "queue.edit" => QueueEdit(EditParams) -> Empty;
    "queue.sendNow" => QueueSendNow(RunParams) -> SentNow;
    /// Releases a held queue.
    "queue.resume" => QueueResume(ThreadParams) -> Empty;
    "requests.respond" => RequestsRespond(RespondParams) -> Empty;
    /// A piece of a file the client attaches; the last names it in the host's folder.
    "attachments.write" => AttachmentsWrite(WriteParams) -> Written;
    /// A piece of an attachment from an offset.
    "attachments.read" => AttachmentsRead(ReadParams) -> Piece;
    /// What starts a chat's CLI, asked by `koyo cli-chat run`.
    "cli.launch" => CliLaunch(LaunchParams) -> Launch;
    /// What a chat's CLI said of itself, passed on by `koyo cli-chat report`.
    "cli.report" => CliReport(ReportParams) -> Reported;
    /// What a chat was asked as it was opened, for its CLI to start with.
    "cli.ask" => CliAsk(AskParams) -> Empty;
    /// Sets Koyo up in a provider's own CLI, or takes it out.
    "cli.setup" => CliSetup(SetupParams) -> Empty;
    /// A CLI chat that can't come back.
    "cli.forget" => CliForget(ForgetParams) -> Empty;
    /// Holds a worktree's chats for a move, once none is at work, waits on its person or runs a
    /// task in the background, saying which it waits for meanwhile (`move.waiting`); no turn of
    /// them starts until the move ends. A hold is the move's, kept until it's released or the
    /// chats are forgotten: asked again for the same move, on any connection, it waits for the
    /// same hold.
    "move.hold" => MoveHold(Holding) -> Held;
    /// Ends a move's hold of a worktree's chats, or its wait for one.
    "move.release" => MoveRelease(OfMove) -> Empty;
    /// A worktree's chats, not subagents, each with whether it's at work: what a move of it takes,
    /// and waits for.
    "move.chats" => MoveChats(Folder) -> Chats;
    /// The next piece of the chats a move holds, starting over after the last.
    "move.handOver" => MoveHandOver(Holding) -> HandedOver;
    /// Writes a piece another host handed over; refuses a chat this host has.
    "move.takeIn" => MoveTakeIn(TakeInParams) -> Empty;
    /// Deletes a worktree's chats, with what they attach and their conversations' files, and ends
    /// any move's hold of them: the source's after a move, or the destination's, undoing a
    /// take-in.
    "move.forget" => MoveForget(Folder) -> Empty;
    /// Makes the connection, on a container's socket, a pipe to the terminal daemon for one of
    /// that container's chats: after the answer, the bytes either way are the daemon's own
    /// protocol, held by the daemon to the container's worktree. A new one for the chat ends the
    /// one before. Refused on the host's own socket.
    "pipe.terminals" => PipeTerminals(PipeParams) -> Empty;
    /// Makes the connection, on a container's socket, a pipe to the app of the window that acts
    /// for one of that container's chats: after the answer, the bytes either way are app
    /// control's frames. A new one for the chat ends the one before. Refused on the host's own
    /// socket, and when no window acts for the chat.
    "pipe.window" => PipeWindow(WindowParams) -> Empty;
    /// Makes the connection, an app's on the host's own socket, the app's end of the window pipe
    /// it was asked for (`pipe.wanted`).
    "pipe.serve" => PipeServe(PipeId) -> Empty;
    /// Refuses the window pipe the app was asked for: the container's process is told why.
    "pipe.refuse" => PipeRefuse(RefuseParams) -> Empty;
    /// A pane of the app's shows a CLI chat.
    "cli.open" => CliOpen(CliOpenParams) -> Empty;
    /// No pane of the app's shows a CLI chat any more.
    "cli.close" => CliClose(ForgetParams) -> Empty;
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
        (models.iter().find(|model| model.id == id)).or_else(|| {
            models
                .iter()
                .find(|model| model.runs.as_deref() == Some(id))
        })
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
    /// What the thread is for, which its agent is briefed on: none for a chat.
    pub brief: Option<Brief>,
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
#[expect(
    clippy::option_option,
    reason = "left out keeps a setting, null resets it to Koyo's, a value sets it"
)]
pub struct UpdateParams {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "given"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "given"
    )]
    pub effort: Option<Option<Effort>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "given"
    )]
    pub permission: Option<Option<Mode>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<bool>,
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
