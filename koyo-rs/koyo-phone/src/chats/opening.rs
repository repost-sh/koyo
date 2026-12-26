//! A thread opened on its host, and opened again as the host is reached again: from where it was, or
//! from the start when its opening was cut off with the host's connection, or the host was out of
//! reach. The person asked for it once and its screen waits, so it waits here rather than fail.

use std::sync::Arc;

use koyo_chat_api::client::ClientError;
use koyo_chat_api::ids::ThreadId;
use koyo_chat_api::methods::OpenParams;
use koyo_pool_api::DeviceId;

use super::held::{Begun, Held, OpenOutcome, Slot, publish_thread};
use crate::error::PhoneError;
use crate::follows::{self, Followed};
use crate::shared::Shared;

/// Opens `thread` on `host`: handed on as it is now, and from then on each time it changes, all
/// in the feed's one order, so whatever grows in it comes after what it grows. Events arriving
/// while `open_thread` is in flight are buffered and replayed onto the snapshot, and a concurrent
/// [`super::leave`] closes the stream cleanly rather than leaking an open thread. One cut off as its
/// host's connection ended, or whose host is out of reach, didn't fail: it's opened as the host is
/// reached again, unless it's left first.
pub fn open(shared: &Arc<Shared>, host: DeviceId, thread: ThreadId) -> Result<(), PhoneError> {
    shared.address_of(host)?;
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
    let begun = Begun {
        key,
        generation,
        since_seq,
    };
    match open_now(shared, &begun) {
        Err(Unopened::CutOff(error)) => {
            log::info!("a chat opens once {host} is reached again: {error}");
            follows::follow(shared, &kept)
        }
        Err(Unopened::Failed(error)) => Err(error),
        Ok(()) => Ok(()),
    }
}

/// Why a thread didn't open.
enum Unopened {
    /// Its host's connection ended first, or the host is out of reach: it waits for the next.
    CutOff(PhoneError),
    Failed(PhoneError),
}

/// Opens the thread `begun` on its host's connection now, connected now if none is up.
fn open_now(shared: &Arc<Shared>, begun: &Begun) -> Result<(), Unopened> {
    let Begun {
        key,
        generation,
        since_seq,
    } = begun;
    let host = key.0;
    let abort = |cut_off| {
        let mut held = shared.chats_open.held.lock();
        held.abort_open(key.clone(), *generation, cut_off);
    };
    let services = shared.services(host).map_err(|error| {
        abort(false);
        Unopened::Failed(error)
    })?;
    let params = OpenParams {
        thread_id: key.1.clone(),
        since_seq: *since_seq,
    };
    let opened = services.chats.open_thread(&params);
    let cut_off = matches!(opened, Err(ClientError::Closed | ClientError::Offline(_)));
    let snapshot = match shared.answer(host, opened) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            abort(cut_off);
            return Err(if cut_off {
                Unopened::CutOff(error)
            } else {
                Unopened::Failed(error)
            });
        }
    };
    let outcome = OpenOutcome::from_snapshot(snapshot, since_seq.is_some());
    let should_close = (shared.chats_open.held.lock()).finish_open(key, *generation, outcome, &shared.feed);
    if should_close {
        services.chats.close_thread(&key.1);
    }
    Ok(())
}

/// Opens each thread open on `host` again from where it was, as its follow ended or the host's
/// connection is back: the host sends what came since; and each whose opening was cut off. The first
/// that couldn't be, if any.
pub fn reopen(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    let caught_up = catch_up(shared, host);
    let waiting = (shared.chats_open.held.lock()).begin_waiting(host, &shared.feed);
    waiting.iter().fold(caught_up, |reopened, begun| {
        let opened = open_now(shared, begun);
        reopened.and(opened.map_err(|unopened| match unopened {
                Unopened::CutOff(error) | Unopened::Failed(error) => error,
            }))
        })
}

/// Opens each thread open on `host` again from where it was. The first that couldn't be, if any.
fn catch_up(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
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
        let Held {
            threads,
            verbosity,
            back,
            ..
        } = &mut *held;
        let key = (host, thread);
        let Some(Slot::Open(replica)) = threads.get_mut(&key) else {
            continue;
        };
        replica.catch_up(snapshot);
        publish_thread(&shared.feed, host, replica, *verbosity, back.get(&key));
    }
    reopened
}
