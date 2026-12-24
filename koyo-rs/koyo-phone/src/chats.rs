//! A host's chats as the phone shows them (`docs/chat.md` 5): its threads, and each thread the
//! app opened, kept as the host last told it (`Replica`) and handed on with its rows as it opens
//! and each time it changes, laid out at the verbosity the app chose, and again each time it
//! chooses another; text the agent streams into an item handed on as only that, in order with
//! the rest.
//! A message goes with its files, each sent up in pieces as it is sent (`docs/remote.md` 6.4),
//! and waits in the thread's queue while a turn is on, where the app works it (`queue`). A file a
//! chat names, a picture above all, is read back from its host into a folder of the app's.
//! The threads open on a host are kept followed (`follows`): as its agent host or its connection
//! comes back, each is opened again from where it was.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use futures::executor::block_on_stream;
use koyo_chat_api::events::Event;
use koyo_chat_api::ids::{ItemId, MessageId, ThreadId};
use koyo_chat_api::kept::{self, Rendition};
use koyo_chat_api::methods::{
    Catalog, CatalogParams, CreateParams, Delivery, GetCatalog, OpenParams, SendParams, StopParams,
    TabParams, ThreadParams, ThreadsCreate, ThreadsPictures, ThreadsRead, ThreadsTab,
    ThreadsUpdate, TurnsSend, TurnsStop, UpdateParams,
};
use koyo_chat_api::model::{Attachment, Item, Prompt, Thread};
use koyo_chat_api::session::Notice;
use koyo_chat_api::verbosity::Preset;
use koyo_pool_api::DeviceId;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

mod held;
pub mod queue;

use crate::error::PhoneError;
use crate::follows::{self, Followed};
use crate::home::Part;
use crate::lists;
use crate::services::Services;
use crate::shared::Shared;
use crate::update::{ThreadView, Update, slim_item};
use held::{Held, OpenOutcome, Slot, publish_thread};

/// A file to send with a message: where the app put it, and the name and type it goes by; or, for one
/// the chat's host has already, as a picture of the chat included in it, its name there, by which it's sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileToSend {
    pub path: PathBuf,
    pub name: String,
    pub mime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_host: Option<String>,
}

/// The threads open, by host, and how much of their work shows.
#[derive(Default)]
pub struct Open {
    held: Mutex<Held>,
}

impl Open {
    /// Forgets the threads open or cached on `host`.
    pub fn forget(&self, host: &DeviceId) {
        let mut held = self.held.lock();
        held.threads.retain(|(on, _), _| on != host);
        held.cached.retain(|(on, _), _| on != host);
    }
}

/// Lays every thread out at `preset` from now on, as the Mac does at the verbosity of that name,
/// and hands each thread open here on as it shows then.
pub fn verbosity(shared: &Shared, preset: Preset) {
    let mut held = shared.chats_open.held.lock();
    held.verbosity = preset.verbosity();
    for ((host, _), slot) in &held.threads {
        if let Slot::Open(replica) = slot {
            publish_thread(&shared.feed, *host, replica, held.verbosity);
        }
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
/// in the feed's one order, so whatever grows in it comes after what it grows. Events arriving
/// while `open_thread` is in flight are buffered and replayed onto the snapshot, and a concurrent
/// [`leave`] closes the stream cleanly rather than leaking an open thread.
pub fn open(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let kept = Followed::OpenThreads(host);
    if !shared.follows.follows(&kept) {
        follows::follow(shared, &kept)?;
    }
    let key = (host, thread);
    let (generation, since_seq) = shared
        .chats_open
        .held
        .lock()
        .begin_open(key.clone(), &shared.feed);
    let params = OpenParams {
        thread_id: key.1.clone(),
        since_seq,
    };
    let snapshot = match shared.answer(host, services.chats.open_thread(&params)) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            shared.chats_open.held.lock().abort_open(key, generation);
            return Err(error);
        }
    };
    let outcome = OpenOutcome::from_snapshot(snapshot, since_seq.is_some());
    let should_close = shared
        .chats_open
        .held
        .lock()
        .finish_open(&key, generation, outcome, &shared.feed);
    if should_close {
        services.chats.close_thread(&key.1);
    }
    Ok(())
}

/// Returns the full item `item_id` from the local open or cached replica for `thread` on `host`,
/// used when the user expands a collapsed work row without any network round trip.
pub fn item(shared: &Shared, host: DeviceId, thread: &ThreadId, item_id: &ItemId) -> Option<Item> {
    let key = (host, thread.clone());
    let held = shared.chats_open.held.lock();
    let replica = held.replica(&key)?;
    let found = replica.items.iter().find(|it| it.id == *item_id)?;
    Some(slim_item(found, true, true))
}

/// Preloads `thread` on `host` into the local LRU cache and hands it on as `Update::Thread`
/// without keeping a live subscription open, skipping threads already actively followed.
pub fn warm(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    let key = (host, thread);
    let (since_seq, verbosity) = {
        let held = shared.chats_open.held.lock();
        if held.threads.contains_key(&key) {
            return Ok(());
        }
        (
            held.cached.get(&key).map(|entry| entry.replica.seq()),
            held.verbosity,
        )
    };
    let services = shared.services(host)?;
    let params = OpenParams {
        thread_id: key.1.clone(),
        since_seq,
    };
    let snapshot = shared.answer(host, services.chats.snapshot_thread(&params))?;
    let outcome = OpenOutcome::from_snapshot(snapshot, since_seq.is_some());
    let prebuilt = match &outcome {
        OpenOutcome::Full(replica) => Some((verbosity, Box::new(ThreadView::of(replica, verbosity)))),
        OpenOutcome::Delta(_) => None,
    };
    shared
        .chats_open
        .held
        .lock()
        .finish_warm(key, outcome, prebuilt, &shared.feed);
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

/// Stops following `thread` on `host`: it changes no more here, keeping its replica cached for
/// fast incremental reopen.
pub fn leave(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    let open = (host, thread);
    shared.chats_open.held.lock().leave(&open);
    let services = shared.services(host)?;
    services.chats.close_thread(&open.1);
    Ok(())
}

/// The person has seen `thread` on `host`: what it has new isn't, here at once, and on every
/// other device as the host tells it.
pub fn read(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    lists::seen(shared, host, &thread);
    let services = shared.services(host)?;
    let params = ThreadParams { thread_id: thread };
    shared
        .answer(host, services.chats.request::<ThreadsRead>(&params))
        .map(drop)
}

/// Closes `thread` on `host` on every device: no tab shows it any more, which stops it. It
/// changes no more here either and leaves the local cache.
pub fn close(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let params = TabParams {
        thread_id: thread.clone(),
        open: false,
    };
    shared.answer(host, services.chats.request::<ThreadsTab>(&params))?;
    let key = (host, thread);
    {
        let mut held = shared.chats_open.held.lock();
        held.threads.remove(&key);
        held.cached.remove(&key);
    }
    services.chats.close_thread(&key.1);
    Ok(())
}

/// Sends `text` to `thread` on `host`, those of its `files` the host hasn't first sent up in
/// pieces: a turn of its own, or, while one is on, a message that waits in the queue after it, as
/// the Mac's Enter sends.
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
        if let Some(there) = &file.on_host {
            attachments.push(Attachment::new(there, &file.name, &file.mime));
            continue;
        }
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
        delivery: Delivery::Queue,
    };
    shared
        .answer(host, services.chats.request::<TurnsSend>(&params))
        .map(drop)
}

/// Every picture of `thread` on `host`, however far back, in its timeline's order.
pub fn pictures(
    shared: &Arc<Shared>,
    host: DeviceId,
    thread: ThreadId,
) -> Result<Vec<Attachment>, PhoneError> {
    let services = shared.services(host)?;
    let params = ThreadParams { thread_id: thread };
    shared.answer(host, services.chats.request::<ThreadsPictures>(&params))
}

/// Where the file `file` of a chat on `host` is in `folder` as `rendition`, read from the host the
/// first time.
pub fn read_file(
    shared: &Arc<Shared>,
    host: DeviceId,
    file: &str,
    rendition: Rendition,
    folder: &Path,
) -> Result<PathBuf, PhoneError> {
    let path = kept::place(folder, file, rendition)
        .map_err(|error| PhoneError::File(error.to_string()))?;
    if !path.exists() {
        let services = shared.services(host)?;
        shared.answer(host, services.chats.save(file, rendition, &path))?;
    }
    Ok(path)
}

/// Where each of the pictures `files` of a chat on `host` is in `folder` at a tile's size, those not
/// there yet read from the host all at once; one it has none of is left out.
pub fn read_thumbnails(
    shared: &Arc<Shared>,
    host: DeviceId,
    files: Vec<String>,
    folder: &Path,
) -> Result<HashMap<String, PathBuf>, PhoneError> {
    kept::thumbnails(files, folder, |missing| {
        let services = shared.services(host)?;
        shared.answer(host, services.chats.save_thumbnails(missing, folder))
    })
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
                        Event::CliSummary(summary) => {
                            lists::terminals::cli_said(&shared, host, summary);
                        }
                        event => heard(&shared, host, event),
                    },
                    Notice::Disconnected => {
                        lists::terminals::cli_unheard(&shared, host);
                        follows::wake(&shared, |followed| {
                            *followed == Followed::Part(host, Part::Chats)
                                || *followed == Followed::OpenThreads(host)
                        });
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
/// is now. Events arriving while a thread is still opening are buffered for replay onto its
/// snapshot.
fn heard(shared: &Shared, host: DeviceId, event: Event) {
    let thread_id = match &event {
        Event::ThreadChanged(changed) => &changed.thread_id,
        Event::ThreadBeside(told) => &told.thread_id,
        Event::ItemAppended(appended) => &appended.thread_id,
        _ => return,
    };
    let mut held = shared.chats_open.held.lock();
    let Held {
        threads, verbosity, ..
    } = &mut *held;
    let Some(slot) = threads.get_mut(&(host, thread_id.clone())) else {
        return;
    };
    match slot {
        Slot::Opening { pending, .. } => pending.push(event),
        Slot::Open(replica) => match event {
            Event::ThreadChanged(changed) => {
                replica.apply(*changed);
                publish_thread(&shared.feed, host, replica, *verbosity);
            }
            Event::ThreadBeside(told) => {
                replica.beside = told.beside;
                publish_thread(&shared.feed, host, replica, *verbosity);
            }
            Event::ItemAppended(appended) if replica.append(&appended) => {
                shared.feed.update(Update::ThreadAppended {
                    host,
                    thread: appended.thread_id,
                    item: appended.item_id,
                    text: appended.text,
                });
            }
            _ => {}
        },
    }
}

/// Opens each thread open on `host` again from where it was, as its follow ended or the host's
/// connection is back: the host sends what came since. The first that couldn't be, if any.
pub fn reopen(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    let open: Vec<(ThreadId, u64)> = (shared.chats_open.held.lock().threads.iter())
        .filter_map(|((on, thread), slot)| match slot {
            Slot::Open(replica) if *on == host => Some((thread.clone(), replica.seq())),
            _ => None,
        })
        .collect();
    if open.is_empty() {
        return Ok(());
    }
    let services = shared.services(host)?;
    let mut reopened = Ok(());
    for (thread, seq) in open {
        let params = OpenParams {
            thread_id: thread.clone(),
            since_seq: Some(seq),
        };
        let snapshot = match shared.answer(host, services.chats.open_thread(&params)) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                reopened = reopened.and(Err(error));
                continue;
            }
        };
        let mut held = shared.chats_open.held.lock();
        let verbosity = held.verbosity;
        let Some(Slot::Open(replica)) = held.threads.get_mut(&(host, thread)) else {
            continue;
        };
        replica.catch_up(snapshot);
        publish_thread(&shared.feed, host, replica, verbosity);
    }
    reopened
}

#[cfg(test)]
mod tests;
