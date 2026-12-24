//! A session with one agent host, as the app and the phone keep one (`docs/chat.md` 5.1): a
//! connection made at the first call, and again at the first call after it ended, whose calls
//! are the client's ([`Session::client`]). Every connection tells the host the person's
//! preferences before anything else, so whatever call starts a host, its sessions open as they
//! say.
//!
//! What's followed on it is followed for as long as it lasts: the chats as lists show them
//! ([`Session::follow_threads`]) and each chat open ([`Session::open_thread`]), each change told
//! every subscriber as it comes ([`Notice::Event`]). When the connection ends, the subscribers
//! are told ([`Notice::Disconnected`]), ahead of anything from the next, and what was followed
//! is followed no more until it's followed again, on the next connection.
//!
//! Calls that change a chat go in order (`ordered`), one after another, on a thread of the
//! session's own. One that changes which chats have tabs may be answered before the follow of
//! the chats has told what it changed: asked marked (`ordered_marked`), the mark it answers is
//! told the subscribers once every change the host sent before the answer is in
//! ([`Notice::Answered`]).

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use crossbeam_channel::Sender;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::channel::oneshot;
use koyo_rpc::channel::Pipe;
use parking_lot::Mutex;

use crate::client::{Client, ClientError, EachThumbnail, Following};
use crate::events::Event;
use crate::ids::ThreadId;
use crate::kept::{Rendition, Saving};
use crate::methods::{
    ClientKind, Empty, Method, OpenParams, Preferences, PreferencesSet, ThreadSnapshot,
};
use crate::model::ThreadSummary;
use crate::moves::FolderHeld;

/// A mark a session puts among what it tells its subscribers where the answer to a marked call
/// came: whatever the host told before that answer is before the mark
/// ([`Session::ordered_marked`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mark(pub u64);

/// What a subscriber hears.
#[derive(Clone, Debug)]
pub enum Notice {
    Event(Box<Event>),
    /// The answer to a call asked with [`Session::ordered_marked`] came here: every change the
    /// host told before it is in.
    Answered(Mark),
    /// The connection ended: what it was following must be followed again. It comes before
    /// anything from the connection after it.
    Disconnected,
}

type Subscribers = Mutex<Vec<UnboundedSender<Notice>>>;

/// A call waiting its turn in the queue.
type Job = Box<dyn FnOnce() + Send>;

/// Makes a client of the host, connected now: how a session reaches it, each time it does.
type Connect = Box<dyn Fn() -> Result<Client, ClientError> + Send + Sync>;

/// A session with one host. Calls may come from many threads at once.
pub struct Session {
    shared: Arc<Shared>,
    queue: Sender<Job>,
    /// The next mark a marked call puts among the notices.
    marks: AtomicU64,
    /// The files being read of the host into a folder of this device's.
    pub(crate) saving: Saving,
}

/// What the session and the follows of each of its connections share.
struct Shared {
    connect: Connect,
    live: Mutex<Option<Arc<Live>>>,
    subscribers: Subscribers,
    /// The person's preferences, which every connection tells the host first.
    preferences: Mutex<Option<Preferences>>,
}

/// One connection, and what's followed on it.
struct Live {
    client: Client,
    /// The chats as lists show them, once followed.
    threads: Mutex<Option<Following>>,
    /// Each chat open, by its id.
    opened: Mutex<HashMap<ThreadId, Following>>,
    /// How far the follow of the chats has told, and the marks that wait for it.
    marks: Arc<Mutex<Marks>>,
    /// Set once the connection or any follow on it has already queued teardown.
    ending: AtomicBool,
}

/// The changes the follow of the chats told the subscribers on one connection, and the marks
/// waiting for the changes the host told before their answers.
#[derive(Default)]
struct Marks {
    heard: u64,
    waiting: Vec<(u64, Mark)>,
}

impl Marks {
    /// The answer that `mark` waits for came, after the host told `told` changes: the mark is
    /// told once they're all in.
    fn answered(&mut self, told: u64, mark: Mark, subscribers: &Subscribers) {
        if self.heard >= told {
            tell(subscribers, &Notice::Answered(mark));
        } else {
            self.waiting.push((told, mark));
        }
    }

    /// A change of the follow of the chats was told: the marks waiting for it come after it.
    fn heard_one(&mut self, subscribers: &Subscribers) {
        self.heard += 1;
        let heard = self.heard;
        let (due, waiting) = self.waiting.drain(..).partition(|(told, _)| *told <= heard);
        self.waiting = waiting;
        for (_, mark) in due {
            tell(subscribers, &Notice::Answered(mark));
        }
    }
}

impl Session {
    /// A session with the host `connect` makes a client of each time it connects. Nothing
    /// connects until the first call.
    pub fn new(
        connect: impl Fn() -> Result<Client, ClientError> + Send + Sync + 'static,
    ) -> io::Result<Arc<Session>> {
        let (queue, jobs) = crossbeam_channel::unbounded::<Job>();
        std::thread::Builder::new()
            .name("chat-session-queue".into())
            .spawn(move || {
                for job in jobs {
                    job();
                }
            })?;
        Ok(Arc::new(Session {
            shared: Arc::new(Shared {
                connect: Box::new(connect),
                live: Mutex::new(None),
                subscribers: Mutex::default(),
                preferences: Mutex::new(None),
            }),
            queue,
            marks: AtomicU64::new(1),
            saving: Saving::default(),
        }))
    }

    /// A session with the host at the other end of the pipes `connect` opens, its socket or a
    /// pipe to another machine's, as a client of `kind` of Koyo's `release`. Nothing connects
    /// until the first call.
    pub fn over<P: Into<Pipe>>(
        connect: impl Fn() -> io::Result<P> + Send + Sync + 'static,
        kind: ClientKind,
        release: impl Into<String>,
    ) -> io::Result<Arc<Session>> {
        let release = release.into();
        Session::new(move || {
            let pipe = connect().map_err(ClientError::Offline)?;
            Client::on(pipe, kind, release.clone())
        })
    }

    /// Every change of what's followed from now on, the marks of marked calls, and word when a
    /// connection ends.
    pub fn subscribe(&self) -> UnboundedReceiver<Notice> {
        let (tx, rx) = unbounded();
        self.shared.subscribers.lock().push(tx);
        rx
    }

    /// The client of the connection now, connected now if none is open: every call of the host's
    /// is made on it, and blocks.
    pub fn client(&self) -> Result<Client, ClientError> {
        Ok(self.live()?.client.clone())
    }

    /// Whether a connection is open: a call made now goes on it, starting no host.
    pub fn is_open(&self) -> bool {
        (self.shared.live.lock().as_ref()).is_some_and(|live| !live.client.is_closed())
    }

    /// Asks the host for `M` and waits for the answer, connecting first if need be; blocks, so
    /// call it off the UI thread. For what takes as long as it takes and depends on nothing
    /// else; what changes a chat goes through [`Self::ordered`].
    pub fn request<M: Method>(&self, params: &M::Params) -> Result<M::Result, ClientError> {
        self.client()?.call::<M>(params.clone())
    }

    /// Asks `ask` of the session after everything asked in order before, whatever the caller
    /// does with the future: it has its place in the queue as this returns. Doesn't block.
    pub fn ordered_with<T, A>(
        self: &Arc<Self>,
        ask: A,
    ) -> impl Future<Output = Result<T, ClientError>> + Send + 'static + use<T, A>
    where
        T: Send + 'static,
        A: FnOnce(&Session) -> Result<T, ClientError> + Send + 'static,
    {
        let (tx, answer) = oneshot::channel();
        let session = Arc::clone(self);
        let _ = self.queue.send(Box::new(move || {
            let _ = tx.send(ask(&session));
        }));
        async move { answer.await.unwrap_or(Err(ClientError::Closed)) }
    }

    /// Asks the host for `M` after everything asked in order before (`ordered_with`).
    pub fn ordered<M: Method>(
        self: &Arc<Self>,
        params: M::Params,
    ) -> impl Future<Output = Result<M::Result, ClientError>> + Send + 'static + use<M> {
        self.ordered_with(move |session| session.request::<M>(&params))
    }

    /// Asks the host for `M` as [`Self::ordered`] does, and has the mark this answers told the
    /// subscribers once every change the host told before the answer is in. No mark comes for a
    /// call that wasn't answered, as its future says.
    pub fn ordered_marked<M: Method>(
        self: &Arc<Self>,
        params: M::Params,
    ) -> (
        Mark,
        impl Future<Output = Result<M::Result, ClientError>> + Send + 'static + use<M>,
    ) {
        let mark = Mark(self.marks.fetch_add(1, Ordering::Relaxed));
        let answer = self.ordered_with(move |session| {
            let live = session.live()?;
            let answer = M::call(&live.client, params, crate::client::REQUEST_TIMEOUT)?;
            (live.marks.lock()).answered(answer.told, mark, &session.shared.subscribers);
            Ok(answer.value)
        });
        (mark, answer)
    }

    /// Asks the host for `M` in its place in the queue if a connection is open; with none,
    /// nothing is asked and no host is started.
    pub fn ordered_if_open<M: Method>(
        self: &Arc<Self>,
        params: M::Params,
    ) -> Option<impl Future<Output = Result<M::Result, ClientError>> + Send + 'static + use<M>>
    {
        self.is_open().then(|| self.ordered::<M>(params))
    }

    /// Keeps the person's preferences, which every connection from now on tells the host first.
    /// With a connection open, the host is told now, after what's asked already; with none,
    /// nothing is told and no host is started.
    pub fn set_preferences(
        self: &Arc<Self>,
        preferences: Preferences,
    ) -> Option<impl Future<Output = Result<Empty, ClientError>> + Send + 'static + use<>> {
        *self.shared.preferences.lock() = Some(preferences.clone());
        self.ordered_if_open::<PreferencesSet>(preferences)
    }

    /// The host's chats as lists show them now, and each change after told the subscribers, for
    /// as long as this connection lasts: the CLI chats it has heard from and the folders a move
    /// holds are told them first, ahead of the answer.
    pub fn follow_threads(&self) -> Result<Vec<ThreadSummary>, ClientError> {
        let live = self.live()?;
        let (shared, marks) = (Arc::downgrade(&self.shared), Arc::clone(&live.marks));
        let deliver = move |event: Event| {
            let Some(shared) = shared.upgrade() else {
                return false;
            };
            let mut marks = marks.lock();
            tell(&shared.subscribers, &Notice::Event(Box::new(event)));
            marks.heard_one(&shared.subscribers);
            true
        };
        let (now, following) = live.client.follow_threads(deliver)?;
        watch_end(
            &self.shared,
            &live,
            following.ended(),
            "a chat follow",
        )?;
        let told = (now.cli_chats.into_iter().map(Event::CliSummary)).chain(
            now.held
                .into_iter()
                .map(|cwd| Event::FolderHeld(FolderHeld { cwd, held: true })),
        );
        for event in told {
            self.shared.tell(&Notice::Event(Box::new(event)));
        }
        *live.threads.lock() = Some(following);
        Ok(now.summaries)
    }

    /// The chat `params` names, as it is now, and each change after told the subscribers, for as
    /// long as this connection lasts, until [`Self::close_thread`].
    pub fn open_thread(&self, params: &OpenParams) -> Result<ThreadSnapshot, ClientError> {
        let live = self.live()?;
        let shared = Arc::downgrade(&self.shared);
        let deliver = move |event: Event| tell_weak(&shared, &Notice::Event(Box::new(event)));
        let (snapshot, following) = live.client.open_thread(params, deliver)?;
        watch_end(
            &self.shared,
            &live,
            following.ended(),
            "a chat follow",
        )?;
        live.opened
            .lock()
            .insert(params.thread_id.clone(), following);
        Ok(snapshot)
    }

    /// Reads the current snapshot of the chat `params` names without keeping a live subscription
    /// open on this connection.
    pub fn snapshot_thread(&self, params: &OpenParams) -> Result<ThreadSnapshot, ClientError> {
        self.live()?.client.snapshot_thread(params)
    }

    /// Lets go of chat `id`, open on this connection: its changes are told no more.
    pub fn close_thread(&self, id: &ThreadId) {
        let live = self.shared.live.lock().clone();
        if let Some(live) = live {
            live.opened.lock().remove(id);
        }
    }

    /// The connection now, made now if none is open: one that ended is let go first, which the
    /// subscribers are told, unless the watch over it told them already. A new one tells the
    /// host the person's preferences first.
    fn live(&self) -> Result<Arc<Live>, ClientError> {
        let mut live = self.shared.live.lock();
        if let Some(now) = live.as_ref().filter(|now| !now.client.is_closed()) {
            return Ok(Arc::clone(now));
        }
        if live.take().is_some() {
            self.shared.tell(&Notice::Disconnected);
        }
        let client = (self.shared.connect)()?;
        let preferences = self.shared.preferences.lock().clone();
        if let Some(preferences) = preferences {
            client.call::<PreferencesSet>(preferences)?;
        }
        let made = Arc::new(Live {
            client,
            threads: Mutex::new(None),
            opened: Mutex::default(),
            marks: Arc::default(),
            ending: AtomicBool::new(false),
        });
        let closed = made.client.closed();
        watch_end(
            &self.shared,
            &made,
            async move {
                closed.await;
                true
            },
            "an agent host's connection",
        )?;
        *live = Some(Arc::clone(&made));
        Ok(made)
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}

impl Shared {
    fn tell(&self, notice: &Notice) {
        tell(&self.subscribers, notice);
    }

    /// The connection `ended` ended: if it's the one now, it's let go, with what's followed on
    /// it, and the subscribers are told.
    fn ended(&self, ended: &Weak<Live>) {
        let mut live = self.live.lock();
        if live
            .as_ref()
            .is_some_and(|now| Weak::ptr_eq(&Arc::downgrade(now), ended))
        {
            *live = None;
            self.tell(&Notice::Disconnected);
        }
    }
}

/// Watches `when` on `live` (either the underlying transport closing or an active follow stream
/// ending on its own): if it resolves `true` while `live` hasn't already queued teardown, lets
/// `live` go so subscribers hear [`Notice::Disconnected`] and re-follow everything cleanly.
fn watch_end(
    shared: &Arc<Shared>,
    live: &Arc<Live>,
    when: impl Future<Output = bool> + Send + 'static,
    what: &'static str,
) -> Result<(), ClientError> {
    let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
    let (watched, shared) = (Arc::downgrade(live), Arc::downgrade(shared));
    runtime.spawn(async move {
        if !when.await {
            return;
        }
        let Some(live) = watched.upgrade() else {
            return;
        };
        if live.ending.swap(true, Ordering::AcqRel) {
            return;
        }
        drop(live);
        let ended = tokio::task::spawn_blocking(move || {
            if let Some(shared) = shared.upgrade() {
                shared.ended(&watched);
            }
        });
        if let Err(error) = ended.await {
            log::warn!("the end of {what} wasn't taken in: {error}");
        }
    });
    Ok(())
}

/// Tells every subscriber `notice`; one that let go is forgotten.
fn tell(subscribers: &Subscribers, notice: &Notice) {
    (subscribers.lock()).retain(|subscriber| subscriber.unbounded_send(notice.clone()).is_ok());
}

/// Tells the subscribers of the session `shared` is of `notice`, while it's kept: whether it is.
fn tell_weak(shared: &Weak<Shared>, notice: &Notice) -> bool {
    let Some(shared) = shared.upgrade() else {
        return false;
    };
    shared.tell(notice);
    true
}

impl Session {
    /// Sends what `bytes` reads to the host as a file called `name`, of type `mime`, and gives
    /// the attachment the host named it as (`Client::upload`). Blocks, so call it off the UI
    /// thread.
    pub fn upload(
        &self,
        name: &str,
        mime: &str,
        bytes: &mut dyn io::Read,
    ) -> Result<crate::model::Attachment, ClientError> {
        self.client()?.upload(name, mime, bytes)
    }

    /// Writes the attachment `file`, as `rendition`, into `into` as the host reads it back
    /// (`Client::download`). Blocks like [`Self::upload`].
    pub fn download(
        &self,
        file: &str,
        rendition: Rendition,
        into: &mut dyn io::Write,
    ) -> Result<(), ClientError> {
        self.client()?.download(file, rendition, into)
    }

    /// Hands `each` the host's pictures `files` at a tile's size (`Client::download_thumbnails`).
    /// Blocks like [`Self::upload`].
    pub fn download_thumbnails(
        &self,
        files: &[String],
        each: &mut EachThumbnail<'_>,
    ) -> Result<(), ClientError> {
        self.client()?.download_thumbnails(files, each)
    }
}
