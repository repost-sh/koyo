//! A client of an agent host (`docs/chat.md` 5.1), as `TermClient` is of termd: it reaches the
//! host through a connector and can do nothing but connect (`docs/remote.md` 6.8). This
//! machine's host is reached through `koyo_agent::own::OwnHost`, which alone starts, replaces and
//! stops it. Nothing connects until the first request, and a request made after the connection
//! ended connects again. Every connection tells the host the person's preferences before
//! anything else, so whatever request starts a host, its sessions open as they say. Whoever
//! subscribed hears every event of every connection, the marks of marked requests where their
//! answers came, and word when one ends, ahead of anything from the next.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::channel::oneshot;
use parking_lot::Mutex;

use crate::client::{Client, ClientError, Connected, Heard, Mark};
use crate::protocol::events::Event;
use crate::protocol::methods::{Empty, Method, Preferences, PreferencesSet};

/// What a subscriber hears.
#[derive(Clone, Debug)]
pub enum Notice {
    Event(Box<Event>),
    /// The answer to a request asked with [`AgentClient::ordered_marked`] came here: every
    /// event the host sent before it is in.
    Answered(Mark),
    /// The connection ended: what it was watching must be asked for again. It comes before
    /// anything from the connection after it.
    Disconnected,
}

type Subscribers = Mutex<Vec<UnboundedSender<Notice>>>;

/// A request waiting its turn in the queue.
type Job = Box<dyn FnOnce() + Send>;

/// What a request asks of the client once its turn comes.
type Asking<T> = Box<dyn FnOnce(&AgentClient) -> Result<T, ClientError> + Send>;

/// Hands over a connection to the host that said hello, however the host is reached.
type Connector = Box<dyn Fn() -> Result<Connected, ClientError> + Send + Sync>;

/// The connection in use, and the thread that passes its events on.
struct Live {
    client: Arc<Client>,
    pump: JoinHandle<()>,
}

pub struct AgentClient {
    connect: Connector,
    live: Mutex<Option<Live>>,
    subscribers: Arc<Subscribers>,
    queue: Sender<Job>,
    /// The person's preferences, which every connection tells the host first.
    preferences: Mutex<Option<Preferences>>,
    /// The next mark a marked request puts in the events.
    marks: AtomicU64,
}

impl AgentClient {
    /// A client of the host `connect` reaches: each call hands over a connection that said
    /// hello. Nothing connects until the first request.
    pub fn over(
        connect: impl Fn() -> Result<Connected, ClientError> + Send + Sync + 'static,
    ) -> std::io::Result<Arc<AgentClient>> {
        let (queue, jobs) = crossbeam_channel::unbounded::<Job>();
        std::thread::Builder::new()
            .name("agent-client-queue".into())
            .spawn(move || {
                for job in jobs {
                    job();
                }
            })?;
        Ok(Arc::new(AgentClient {
            connect: Box::new(connect),
            live: Mutex::new(None),
            subscribers: Arc::default(),
            queue,
            preferences: Mutex::new(None),
            marks: AtomicU64::new(1),
        }))
    }

    /// Every event from now on, the marks of marked requests, and word when a connection ends.
    pub fn subscribe(&self) -> UnboundedReceiver<Notice> {
        let (tx, rx) = unbounded();
        self.subscribers.lock().push(tx);
        rx
    }

    /// Asks the host for `M` and waits for the answer, connecting first if need be; blocks, so
    /// call it off the UI thread. For what takes as long as it takes and depends on nothing
    /// else; what changes a thread goes through [`Self::ordered`].
    pub fn request<M: Method>(&self, params: &M::Params) -> Result<M::Result, ClientError> {
        self.connection()?.request::<M>(params)
    }

    /// Asks the host for `M` after everything asked this way before, whatever the caller does
    /// with the future: the request has its place in the queue as this returns. Doesn't block.
    pub fn ordered<M>(
        self: &Arc<Self>,
        params: M::Params,
    ) -> impl Future<Output = Result<M::Result, ClientError>> + Send + 'static + use<M>
    where
        M: Method + 'static,
        M::Params: Send + 'static,
        M::Result: Send + 'static,
    {
        self.queued(Box::new(move |client| client.request::<M>(&params)))
    }

    /// Asks the host for `M` as [`Self::ordered`] does, and has the mark this answers put in
    /// the events where the answer comes: whoever subscribed has every event the host sent
    /// before the answer once they hear [`Notice::Answered`] with it. No mark comes for a
    /// request that wasn't answered, as its future says.
    pub fn ordered_marked<M>(
        self: &Arc<Self>,
        params: M::Params,
    ) -> (
        Mark,
        impl Future<Output = Result<M::Result, ClientError>> + Send + 'static + use<M>,
    )
    where
        M: Method + 'static,
        M::Params: Send + 'static,
        M::Result: Send + 'static,
    {
        let mark = Mark(self.marks.fetch_add(1, Ordering::Relaxed));
        let answer = self.queued(Box::new(move |client| {
            client
                .connection()
                .and_then(|connection| connection.request_marked::<M>(&params, mark))
        }));
        (mark, answer)
    }

    /// Asks the host for `M` in its place in the queue if a connection is open; with none,
    /// nothing is asked and no host is started.
    pub fn ordered_if_open<M>(
        self: &Arc<Self>,
        params: M::Params,
    ) -> Option<impl Future<Output = Result<M::Result, ClientError>> + Send + 'static + use<M>>
    where
        M: Method + 'static,
        M::Params: Send + 'static,
        M::Result: Send + 'static,
    {
        let open = (self.live.lock().as_ref()).is_some_and(|live| !live.client.is_closed());
        open.then(|| self.ordered::<M>(params))
    }

    /// Keeps the person's preferences, which every connection from now on tells the host first.
    /// With a connection open, the host is told now, after what's asked already; with none,
    /// nothing is told and no host is started.
    pub fn set_preferences(
        self: &Arc<Self>,
        preferences: Preferences,
    ) -> Option<impl Future<Output = Result<Empty, ClientError>> + Send + 'static + use<>> {
        *self.preferences.lock() = Some(preferences.clone());
        self.ordered_if_open::<PreferencesSet>(preferences)
    }

    /// Runs `ask` with this client in its place in the queue, and answers what it answered.
    fn queued<T: Send + 'static>(
        self: &Arc<Self>,
        ask: Asking<T>,
    ) -> impl Future<Output = Result<T, ClientError>> + Send + 'static + use<T> {
        let (tx, answer) = oneshot::channel();
        let client = Arc::clone(self);
        let _ = self.queue.send(Box::new(move || {
            let _ = tx.send(ask(&client));
        }));
        async move { answer.await.unwrap_or(Err(ClientError::Closed)) }
    }

    /// The connection in use, made first if it isn't open. A host that speaks another protocol
    /// is a `Mismatch`.
    pub(crate) fn connection(&self) -> Result<Arc<Client>, ClientError> {
        let mut live = self.live.lock();
        if let Some(open) = live.as_ref().filter(|live| !live.client.is_closed()) {
            return Ok(Arc::clone(&open.client));
        }
        if let Some(ended) = live.take()
            && ended.pump.join().is_err()
        {
            log::error!("the agent client's event thread panicked");
        }
        let connected = (self.connect)()?.agreed()?;
        let preferences = self.preferences.lock().clone();
        if let Some(preferences) = preferences {
            connected.client.request::<PreferencesSet>(&preferences)?;
        }
        let client = Arc::new(connected.client);
        let (events, subscribers) = (connected.events, Arc::clone(&self.subscribers));
        let pump = std::thread::Builder::new()
            .name("agent-client-events".into())
            .spawn(move || pass_on(&events, &subscribers))?;
        *live = Some(Live {
            client: Arc::clone(&client),
            pump,
        });
        Ok(client)
    }
}

/// Passes one connection's events and marks on to the subscribers until it ends, then says so.
fn pass_on(events: &Receiver<Heard>, subscribers: &Subscribers) {
    while let Ok(heard) = events.recv() {
        let notice = match heard {
            Heard::Event(event) => Notice::Event(event),
            Heard::Answered(mark) => Notice::Answered(mark),
        };
        tell(subscribers, &notice);
    }
    tell(subscribers, &Notice::Disconnected);
}

fn tell(subscribers: &Subscribers, notice: &Notice) {
    (subscribers.lock()).retain(|subscriber| subscriber.unbounded_send(notice.clone()).is_ok());
}
