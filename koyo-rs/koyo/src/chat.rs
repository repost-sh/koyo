//! The chats (`docs/chat.md` 5.2). The agent host keeps them; the app knows what it was told:
//! every thread's summary, and the rows of the ones a tab shows. One loop takes in what the host
//! says, once a frame however fast it comes, and connects again when the connection ends. The
//! host is this machine's, which the app starts, replaces and stops, or another's, which it only
//! connects to (`docs/remote.md` 6.8).

mod activity;
mod asks;
mod attachments;
mod catalog;
pub(crate) mod chosen;
mod composer;
mod connection;
pub mod drafts;
mod host;
mod host_files;
pub(crate) mod links;
mod machine;
mod marks;
mod message;
mod notify;
mod output;
mod pipes;
mod queued;
mod rewind;
mod rows;
mod settle;
mod sign;
mod spinner;
pub(crate) mod start;
mod status;
mod subagent_bar;
mod subagents;
mod tabs;
mod thread;
mod timeline;
mod view;
#[cfg(feature = "visual-check")]
pub mod visual;
mod work;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, SharedString, Subscription, Task,
    WeakEntity,
};
use koyo_agent::agent_client::{AgentClient, Notice};
use koyo_agent::client::{ClientError, Mark};
use koyo_agent::protocol::cli::{CliChatSummary, ForgetParams};
use koyo_agent::protocol::events::Event;
use koyo_agent::protocol::ids::{CliChatId, RequestId, RunId, ThreadId};
use koyo_agent::protocol::methods::{
    Catalog, CliForget, Delivery, Empty, HistoryParams, Machine, Method, OpenParams, Preferences,
    ProviderStatus, RequestsRespond, RespondParams, Rows, SendParams, Sent, StopParams,
    ThreadParams, ThreadsClose, ThreadsHistory, ThreadsOpen, ThreadsUpdate, TurnsSend, TurnsStop,
    UpdateParams,
};
use koyo_agent::protocol::model::{Prompt, Status, Thread, ThreadSummary};
use koyo_agent::protocol::requests::Response;

use settle::Settling;

use koyo_gateway_control::Service;

use crate::hosts::{self, Heard, REACHING};
use crate::place::HostId;
use status::Shown;
use thread::{ChatThread, ThreadEvent};

pub use asks::{AllowRequest, AllowRequestForChat, DenyRequest};
pub use composer::{
    ImplementPlan, OpenModelMenu, RecallPrompt, SkipQuestion, StopTurn, TogglePlan,
};
pub use activity::Activity;
pub use links::{OpenLinkedPage, open_linked_page};
#[cfg(test)]
pub use activity::Attention;
pub use sign::Sign;
pub use spinner::spinner;
pub use subagent_bar::OpenParent;
pub(crate) use host::own_host;
pub(crate) use pipes::{Served, serve_pipes_with};
pub use tabs::{ChatTabs, heard_at_window};
pub use view::details::ToggleDetails;

/// How many older runs come at a time.
const HISTORY_PAGE: usize = 30;

/// How things stand with the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    /// Nothing asked for it yet: a person who never opens a chat runs no host.
    Idle,
    Connecting,
    Connected,
    /// A host of another build runs chats; only the person can choose to stop them (C9).
    OtherBuild,
    /// It can't be reached, and why; it's tried again unless nothing can be done from here.
    Failed(SharedString),
}

/// What the shell follows of the chats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatsEvent {
    /// What a list of threads shows changed: the tabs follow.
    Summaries,
    /// What the host says of the providers changed: the pages that show it follow.
    Providers,
    /// The host can't be reached for now, or is another build's: what waited to hear it was
    /// reached goes on without it.
    Unreached,
    /// A thread was deleted: its tabs go.
    Removed(ThreadId),
    /// A container's process asks for a window pipe of one of the host's chats, of this window.
    PipeWanted(koyo_agent::protocol::pipes::Wanted),
    /// A person who isn't looking should hear what a chat says.
    News {
        id: ThreadId,
        title: String,
        said: &'static str,
    },
}

pub struct Chats {
    /// The host they're of, as the hosts registry knows it (`crate::hosts`).
    on: HostId,
    /// The host's client; none where the app has none to reach, as the connection says why.
    client: Option<Arc<AgentClient>>,
    summaries: HashMap<ThreadId, ThreadSummary>,
    /// What each chat that runs in its provider's own CLI last said of itself, by the chat's
    /// id, as far as the host this connection reached has heard.
    cli: HashMap<String, CliChatSummary>,
    /// The folders whose chats a move holds (`folder.held`), as the host told this connection:
    /// no turn of them starts and no chat is made there.
    held: HashSet<PathBuf>,
    /// What goes on in each checkout's chats, as the summaries have it.
    checkouts: HashMap<PathBuf, status::CheckoutActivity>,
    /// The threads open with the host, for as long as anything shows them.
    threads: HashMap<ThreadId, WeakEntity<ChatThread>>,
    /// What each checkout a tab shows can choose from, keyed by `(provider, cwd)`.
    catalogs: HashMap<(String, PathBuf), WeakEntity<Catalog>>,
    /// The checkouts in a container that doesn't run yet, as the window lists them: what their
    /// chats can choose from is asked once it runs, as nothing runs there before (`catalog.rs`).
    waiting: HashSet<PathBuf>,
    /// The latest status reported by the host for every registered provider.
    providers: Entity<Vec<ProviderStatus>>,
    /// How asking the host for it goes.
    asking_providers: catalog::ProvidersAsk,
    connection: Connection,
    /// The requests of this client that change which chats have tabs, by their marks, until
    /// each settles (`settle.rs`).
    settling: HashMap<Mark, Settling>,
    /// The attempt to reach the host under way, if any.
    connecting: Option<Task<()>>,
    /// Its window pipes, and its CLI chats a pane shows.
    pipes: pipes::Pipes,
    /// The person's preferences as the client last kept them, which every connection tells the
    /// host first.
    told_preferences: Option<Preferences>,
    /// This machine's settings as last written for its own host (`machine.rs`).
    written_machine: Option<Machine>,
    /// Where what the host's messages attach is read into, to be drawn and opened
    /// (`host_files.rs`); none in tests, which read none of a person's.
    read_files_into: Option<PathBuf>,
    _settings: Subscription,
    _accounts: Option<Subscription>,
    /// The loop over what the host says.
    _following: Option<Task<()>>,
}

impl EventEmitter<ChatsEvent> for Chats {}

/// What's bound for the chats, and what's kept of them, carried over with what `naming` names if
/// it's kept as the builds before kept it.
pub fn init(
    cx: &mut App,
    naming: &crate::place::before::Naming<'_>,
    may: crate::blocking::Blocking<'_>,
) {
    asks::bind_keys(cx);
    composer::bind_keys(cx);
    drafts::init(cx, naming, may);
    host::init(cx, may);
    queued::bind_keys(cx);
    subagent_bar::bind_keys(cx);
    view::details::bind_keys(cx);
    view::picture::bind_keys(cx);
}

impl Chats {
    /// Whether a move holds the chats of the folder `folder`, as the host said.
    pub(crate) fn held(&self, folder: &Path) -> bool {
        self.held.contains(folder)
    }

    /// Whether the host is being reached: it has the app's settings once it is, and not yet.
    pub(crate) fn reaching(&self) -> bool {
        self.connection == Connection::Connecting
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// The host they're of.
    pub fn host(&self) -> HostId {
        self.on
    }

    /// The app's client of the agent host, when it has one.
    pub fn client(&self) -> Option<Arc<AgentClient>> {
        self.client.clone()
    }

    pub fn summary(&self, id: &ThreadId) -> Option<&ThreadSummary> {
        self.summaries.get(id)
    }

    /// What the chat `chat`, which runs in its provider's own CLI, last said of itself.
    pub fn cli_summary(&self, chat: &str) -> Option<&CliChatSummary> {
        self.cli.get(chat)
    }

    /// The host tells of `summary`, as it does of a chat whose CLI reported.
    #[cfg(test)]
    pub(crate) fn heard_cli(&mut self, summary: CliChatSummary, cx: &mut Context<Self>) {
        self.cli.insert(summary.chat.0.clone(), summary);
        self.summaries_changed(cx);
    }

    /// The chat `chat` can't come back: no pane shows it and no closed tab holds it. The host
    /// forgets which conversation it was in.
    fn forget_cli(&mut self, chat: &str, cx: &mut Context<Self>) {
        self.cli.remove(chat);
        let params = ForgetParams {
            chat: CliChatId(chat.to_owned()),
        };
        logged(self.ordered::<CliForget>(params), "forgetting a chat", cx);
    }

    /// Whether thread `id` is one of the host's; `None` while that can't be told, as the host
    /// hasn't listed its threads yet.
    pub fn knows(&self, id: &ThreadId) -> Option<bool> {
        let known = self.summaries.contains_key(id);
        (known || self.connection == Connection::Connected).then_some(known)
    }

    /// The open thread `id`, opened now if it isn't. It stays open as long as it's held.
    pub fn thread(&mut self, id: &ThreadId, cx: &mut Context<Self>) -> Entity<ChatThread> {
        if let Some(thread) = self.threads.get(id).and_then(WeakEntity::upgrade) {
            return thread;
        }
        let thread = cx.new(|_| ChatThread::new(id.clone()));
        let released = id.clone();
        cx.observe_release(&thread, move |chats, _, cx| chats.let_go(&released, cx))
            .detach();
        self.threads.insert(id.clone(), thread.downgrade());
        self.open(thread.clone(), cx);
        thread
    }

    /// Nothing holds thread `id` any more. The host hears so, unless it deleted the thread, and
    /// what's kept of it is the host's. It may be open again by now, which isn't this one.
    fn let_go(&mut self, id: &ThreadId, cx: &mut Context<Self>) {
        if self
            .threads
            .get(id)
            .is_some_and(|thread| thread.upgrade().is_none())
        {
            self.threads.remove(id);
            let params = ThreadParams {
                thread_id: id.clone(),
            };
            logged(self.ordered::<ThreadsClose>(params), "closing a chat", cx);
        }
    }

    /// Asks the host to open `thread`, from what it holds, its snapshot taken in once it comes.
    fn open(&self, thread: Entity<ChatThread>, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return;
        };
        let opened = thread.update(cx, |thread, _| {
            client.ordered::<ThreadsOpen>(OpenParams {
                thread_id: thread.id().clone(),
                since_seq: thread.opening(),
            })
        });
        cx.spawn(async move |_, cx| {
            let opened = opened.await;
            thread.update(cx, |thread, cx| thread.opened(opened, cx));
        })
        .detach();
    }

    /// No pane shows thread `id` any more. The host hears so, unless it deleted the thread.
    fn tab_closed(&mut self, id: &ThreadId, cx: &mut Context<Self>) {
        if self.threads.contains_key(id) || self.summaries.contains_key(id) {
            self.set_tab_open(id, false, cx);
        }
    }

    /// Sends `prompt` to thread `id`, to go as `delivery` says.
    pub fn send(
        &self,
        id: &ThreadId,
        prompt: Prompt,
        delivery: Delivery,
    ) -> impl Future<Output = Result<Sent, ClientError>> + use<> {
        self.ordered::<TurnsSend>(SendParams {
            thread_id: id.clone(),
            prompt,
            delivery,
        })
    }

    /// Asks the host to change thread `id` as `params` say, in its place in the queue.
    pub fn change(
        &self,
        params: UpdateParams,
    ) -> impl Future<Output = Result<Thread, ClientError>> + use<> {
        self.ordered::<ThreadsUpdate>(params)
    }

    /// Says `response` to request `request` of thread `id`.
    pub fn respond(
        &self,
        id: &ThreadId,
        request: RequestId,
        response: Response,
    ) -> impl Future<Output = Result<Empty, ClientError>> + use<> {
        self.ordered::<RequestsRespond>(RespondParams {
            thread_id: id.clone(),
            request_id: request,
            response,
        })
    }

    /// Asks what's running in thread `id` to stop.
    pub fn stop(&self, id: &ThreadId, cx: &mut Context<Self>) {
        let params = StopParams {
            thread_id: id.clone(),
            force: false,
        };
        logged(
            self.ordered::<TurnsStop>(params),
            "stopping a chat's run",
            cx,
        );
    }

    /// A page of `runs` runs of thread `id`, those sent before `before` or the latest, on its own
    /// thread as it may take a while, and with nothing to come in order with.
    pub fn history(
        &self,
        id: &ThreadId,
        before: Option<RunId>,
        runs: u32,
        cx: &App,
    ) -> Task<Result<Rows, ClientError>> {
        let Some(client) = self.client() else {
            return Task::ready(Err(ClientError::Closed));
        };
        let params = HistoryParams {
            thread_id: id.clone(),
            before,
            runs,
        };
        cx.background_spawn(async move { client.request::<ThreadsHistory>(&params) })
    }

    /// Asks the host for `M` in its place in the queue (`AgentClient::ordered`).
    fn ordered<M>(
        &self,
        params: M::Params,
    ) -> impl Future<Output = Result<M::Result, ClientError>> + Send + 'static + use<M>
    where
        M: Method + 'static,
        M::Params: Send + 'static,
        M::Result: Send + 'static,
    {
        let asked = (self.client.as_ref())
            .map(|client| client.ordered::<M>(params))
            .ok_or(ClientError::Closed);
        async move { asked?.await }
    }

    /// Applies one batch of what the host said, in order, each thread touched once.
    fn take_in(&mut self, notices: Vec<Notice>, cx: &mut Context<Self>) {
        let mut touched: HashMap<ThreadId, Vec<ThreadEvent>> = HashMap::new();
        let mut ended = false;
        let mut shown = false;
        let mut settled = Vec::new();
        for notice in notices {
            let event = match notice {
                Notice::Event(event) => event,
                Notice::Answered(mark) => {
                    settled.push(mark);
                    continue;
                }
                Notice::Disconnected => {
                    ended = true;
                    continue;
                }
            };
            match *event {
                Event::ThreadChanged(changed) => {
                    (touched.entry(changed.thread_id.clone()).or_default())
                        .push(ThreadEvent::Changed(changed));
                }
                Event::ThreadBeside(told) => {
                    (touched.entry(told.thread_id).or_default())
                        .push(ThreadEvent::Beside(told.beside));
                }
                Event::ItemAppended(appended) => {
                    (touched.entry(appended.thread_id.clone()).or_default())
                        .push(ThreadEvent::Appended(appended));
                }
                Event::ThreadSummary(summary) => {
                    self.tell_of(&summary, cx);
                    let was = self.summaries.get(&summary.id);
                    if summary.provider == crate::providers::ANTIGRAVITY
                        && was.is_some_and(|was| was.status == Status::Working)
                        && summary.status != Status::Working
                    {
                        crate::accounts::antigravity_turn_ended(cx);
                    }
                    shown |= was.is_none_or(|was| Shown::of(was) != Shown::of(&summary));
                    self.summaries.insert(summary.id.clone(), summary);
                }
                Event::ThreadRemoved(removed) => {
                    self.summaries.remove(&removed.thread_id);
                    shown = true;
                    self.threads.remove(&removed.thread_id);
                    drafts::thread_removed(&removed.thread_id, cx);
                    cx.emit(ChatsEvent::Removed(removed.thread_id));
                }
                Event::HostNotice(notice) => log::info!("the agent host: {}", notice.message),
                Event::ProvidersChanged(_) => self.ask_for_provider(false, cx),
                Event::AccountLimits(limits) => {
                    crate::accounts::limits_heard(&limits, self.on == HostId::This, cx);
                }
                Event::CliSummary(summary) => {
                    shown = true;
                    self.cli.insert(summary.chat.0.clone(), summary);
                }
                Event::FolderHeld(told) => {
                    let folder = PathBuf::from(told.cwd);
                    let changed = if told.held {
                        self.held.insert(folder)
                    } else {
                        self.held.remove(&folder)
                    };
                    if changed {
                        cx.notify();
                    }
                }
                Event::MoveWaiting(_) => {}
                Event::PipeWanted(wanted) => cx.emit(ChatsEvent::PipeWanted(wanted)),
                Event::Unknown { event, .. } => log::debug!("an event of a newer host: {event}"),
            }
        }
        for (id, events) in touched {
            if let Some(thread) = self.threads.get(&id).and_then(WeakEntity::upgrade) {
                thread.update(cx, |thread, cx| thread.take_in(events, cx));
            }
        }
        if shown {
            self.summaries_changed(cx);
        }
        self.heard_settled(settled, cx);
        if ended {
            self.cli.clear();
            self.held.clear();
            self.settling.clear();
            hosts::heard(cx, &self.on, Service::Chats, Heard::Ended);
            self.reach(REACHING.first(), cx);
        }
    }
}

/// Hears how `request`, in the queue already, went, with word in the log if it failed.
fn logged<T: Send + 'static>(
    request: impl Future<Output = Result<T, ClientError>> + Send + 'static,
    what: &'static str,
    cx: &mut Context<Chats>,
) {
    cx.background_spawn(async move {
        if let Err(error) = request.await {
            log::warn!("{what}: {error}");
        }
    })
    .detach();
}

#[cfg(test)]
pub(crate) mod tests;
