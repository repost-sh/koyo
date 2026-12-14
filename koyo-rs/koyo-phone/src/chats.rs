//! A host's chats as the phone shows them (`docs/chat.md` 5): its threads, and each thread the
//! app opened, kept as the host last told it (`Replica`) and handed on with its rows as it opens
//! and each time it changes, laid out at the verbosity the app chose, and again each time it
//! chooses another; text the agent streams into an item handed on as only that, in order with
//! the rest.
//! A message goes with its files, each sent up in pieces as it is sent (`docs/remote.md` 6.4).
//! When the connection to a host ends, each thread open there is opened again from where it
//! was, which connects again.

use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, Weak};

use futures::executor::block_on_stream;
use koyo_agent_wire::agent_client::Notice;
use koyo_agent_wire::protocol::events::Event;
use koyo_agent_wire::protocol::ids::{MessageId, ThreadId};
use koyo_agent_wire::protocol::methods::{
    Catalog, CatalogParams, CreateParams, Delivery, GetCatalog, OpenParams, SendParams, StopParams,
    TabParams, ThreadParams, ThreadsClose, ThreadsCreate, ThreadsOpen, ThreadsTab, ThreadsUpdate,
    TurnsSend, TurnsStop, UpdateParams,
};
use koyo_agent_wire::protocol::model::{Prompt, Thread};
use koyo_agent_wire::replica::Replica;
use koyo_agent_wire::verbosity::{Preset, Verbosity};
use koyo_gateway_wire::DeviceId;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::lists;
use crate::services::Services;
use crate::shared::Shared;
use crate::update::{ThreadView, Update};

/// A file to send with a message: where the app put it, and the name and type it goes by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileToSend {
    pub path: PathBuf,
    pub name: String,
    pub mime: String,
}

/// The threads open, by host, and how much of their work shows.
#[derive(Default)]
pub struct Open {
    held: Mutex<Held>,
}

/// What `Open` holds under its one lock, so a thread is laid out and handed on at the verbosity
/// of the moment, in the order the two change.
#[derive(Default)]
struct Held {
    threads: HashMap<(DeviceId, ThreadId), Replica>,
    verbosity: Verbosity,
}

impl Open {
    /// Forgets the threads open on `host`.
    pub fn forget(&self, host: &DeviceId) {
        self.held.lock().threads.retain(|(on, _), _| on != host);
    }
}

/// Lays every thread out at `preset` from now on, as the Mac does at the verbosity of that name,
/// and hands each thread open here on as it shows then.
pub fn verbosity(shared: &Shared, preset: Preset) {
    let mut held = shared.chats_open.held.lock();
    held.verbosity = preset.verbosity();
    for ((host, _), replica) in &held.threads {
        shared.feed.update(Update::Thread {
            host: *host,
            thread: Box::new(ThreadView::of(replica, held.verbosity)),
        });
    }
}

/// A new thread on `host`, working in `cwd`, set as the agent's settings choose.
pub fn create(shared: &Arc<Shared>, host: DeviceId, cwd: String) -> Result<Thread, PhoneError> {
    let services = shared.services(host)?;
    let params = CreateParams {
        cwd,
        provider: None,
        model: None,
        effort: None,
        fast: false,
        permission: None,
        plan: false,
        brief: None,
    };
    shared.answer(host, services.chats.request::<ThreadsCreate>(&params))
}

/// Opens `thread` on `host`: handed on as it is now, and from then on each time it changes, all
/// in the feed's one order, so whatever grows in it comes after what it grows.
pub fn open(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let params = OpenParams {
        thread_id: thread.clone(),
        since_seq: None,
    };
    let snapshot = shared.answer(host, services.chats.request::<ThreadsOpen>(&params))?;
    let replica = Replica::new(snapshot);
    let mut held = shared.chats_open.held.lock();
    shared.feed.update(Update::Thread {
        host,
        thread: Box::new(ThreadView::of(&replica, held.verbosity)),
    });
    held.threads.insert((host, thread), replica);
    Ok(())
}

/// What the agent `provider` on `host`, its first when `None`, offers a chat working in `cwd`:
/// its models and their efforts, and what a chat that names none runs on and in. Its commands
/// aren't asked for, so the agent isn't started in `cwd` to say them.
pub fn catalog(
    shared: &Arc<Shared>,
    host: DeviceId,
    cwd: String,
    provider: Option<String>,
) -> Result<Catalog, PhoneError> {
    let services = shared.services(host)?;
    let params = CatalogParams {
        provider,
        cwd,
        commands: Some(false),
    };
    shared.answer(host, services.chats.request::<GetCatalog>(&params))
}

/// Sets a thread on `host` to what `params` says, and answers it as it is then; a thread open
/// here is handed on changed as the host tells it.
pub fn update(
    shared: &Arc<Shared>,
    host: DeviceId,
    params: &UpdateParams,
) -> Result<Thread, PhoneError> {
    let services = shared.services(host)?;
    shared.answer(host, services.chats.request::<ThreadsUpdate>(params))
}

/// Stops following `thread` on `host`: it changes no more here.
pub fn leave(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    (shared.chats_open.held.lock())
        .threads
        .remove(&(host, thread.clone()));
    let services = shared.services(host)?;
    let params = ThreadParams { thread_id: thread };
    shared
        .answer(host, services.chats.request::<ThreadsClose>(&params))
        .map(drop)
}

/// Closes `thread` on `host` on every device: no tab shows it any more, which stops it. It
/// changes no more here either.
pub fn close(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let params = TabParams {
        thread_id: thread.clone(),
        open: false,
    };
    shared.answer(host, services.chats.request::<ThreadsTab>(&params))?;
    leave(shared, host, thread)
}

/// Sends `text` to `thread` on `host`, its `files` first sent up in pieces.
pub fn send(
    shared: &Arc<Shared>,
    host: DeviceId,
    thread: ThreadId,
    text: String,
    files: &[FileToSend],
) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let mut attachments = Vec::with_capacity(files.len());
    for file in files {
        let mut bytes = File::open(&file.path)
            .map_err(|error| PhoneError::File(format!("{}: {error}", file.path.display())))?;
        let sent = services.chats.upload(&file.name, &file.mime, &mut bytes);
        attachments.push(shared.answer(host, sent)?);
    }
    let params = SendParams {
        thread_id: thread,
        prompt: Prompt {
            message_id: MessageId::fresh(),
            text,
            attachments,
        },
        delivery: Delivery::Auto,
    };
    shared
        .answer(host, services.chats.request::<TurnsSend>(&params))
        .map(drop)
}

/// Stops `thread`'s turn on `host`.
pub fn stop(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let params = StopParams {
        thread_id: thread,
        force: false,
    };
    shared
        .answer(host, services.chats.request::<TurnsStop>(&params))
        .map(drop)
}

/// Follows what `host`'s agent host tells its client, on a thread of its own, for as long as
/// the phone lives.
pub fn follow(
    shared: &Weak<Shared>,
    host: DeviceId,
    services: &Services,
) -> Result<(), PhoneError> {
    let notices = services.chats.subscribe();
    let following = shared.clone();
    std::thread::Builder::new()
        .name("phone-chats".into())
        .spawn(move || {
            for notice in block_on_stream(notices) {
                let Some(shared) = following.upgrade() else {
                    return;
                };
                match notice {
                    Notice::Event(event) => match *event {
                        Event::ThreadSummary(summary) => lists::summary(&shared, host, summary),
                        Event::ThreadRemoved(removed) => {
                            lists::removed(&shared, host, &removed.thread_id);
                        }
                        event => heard(&shared, host, event),
                    },
                    Notice::Disconnected => {
                        reopen(&shared, host);
                        lists::rewatch_threads(&shared, host);
                    }
                    Notice::Answered(_) => {}
                }
            }
        })
        .map(drop)
        .map_err(|error| PhoneError::Failed(error.to_string()))
}

/// Takes in an event of `host`'s for a thread open here, and hands on what changed: text grown
/// at the end of an item as only that, which changes no row, and any other change as the thread
/// is now.
fn heard(shared: &Shared, host: DeviceId, event: Event) {
    let mut held = shared.chats_open.held.lock();
    let Held { threads, verbosity } = &mut *held;
    match event {
        Event::ThreadChanged(changed) => {
            let Some(replica) = threads.get_mut(&(host, changed.thread_id.clone())) else {
                return;
            };
            replica.apply(*changed);
            shared.feed.update(Update::Thread {
                host,
                thread: Box::new(ThreadView::of(replica, *verbosity)),
            });
        }
        Event::ItemAppended(appended) => {
            let Some(replica) = threads.get_mut(&(host, appended.thread_id.clone())) else {
                return;
            };
            if replica.append(&appended) {
                shared.feed.update(Update::ThreadAppended {
                    host,
                    thread: appended.thread_id,
                    item: appended.item_id,
                    text: appended.text,
                });
            }
        }
        _ => {}
    }
}

/// Opens each thread open on `host` again from where it was, as its connection ended or the
/// host's control connection is back: the request connects again, and the host sends what came
/// since.
pub fn reopen(shared: &Arc<Shared>, host: DeviceId) {
    let open: Vec<(ThreadId, u64)> = (shared.chats_open.held.lock().threads.iter())
        .filter(|((on, _), _)| *on == host)
        .map(|((_, thread), replica)| (thread.clone(), replica.seq()))
        .collect();
    if open.is_empty() {
        return;
    }
    let Ok(services) = shared.services(host) else {
        return;
    };
    for (thread, seq) in open {
        let params = OpenParams {
            thread_id: thread.clone(),
            since_seq: Some(seq),
        };
        let Ok(snapshot) = shared.answer(host, services.chats.request::<ThreadsOpen>(&params))
        else {
            continue;
        };
        let mut held = shared.chats_open.held.lock();
        let verbosity = held.verbosity;
        let Some(replica) = held.threads.get_mut(&(host, thread)) else {
            continue;
        };
        replica.catch_up(snapshot);
        shared.feed.update(Update::Thread {
            host,
            thread: Box::new(ThreadView::of(replica, verbosity)),
        });
    }
}
