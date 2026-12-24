//! What follows a terminal attached: its VT thread's screens handed to the app, its stream
//! attached again once it ends, and its closing on the host.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use crossbeam_channel::Sender;
use futures::channel::mpsc::UnboundedReceiver;
use futures::executor::block_on_stream;
use koyo_pool_api::DeviceId;
use koyo_term_api::{ClientError, ErrorCode, EventKind, Handle};
use koyo_term_session::{Command, Update as VtUpdate};

use super::Attached;
use crate::host::LONGEST_WAIT;
use crate::packed;
use crate::services::{Service, Stood};
use crate::shared::Shared;
use crate::update::Update;

/// Follows what `terminal`'s VT thread says until it's detached or the phone stops, and says
/// on `shown` when its first screen is in.
pub(super) fn follow(
    shared: &Weak<Shared>,
    host: DeviceId,
    terminal: &Handle,
    attached: &Weak<Attached>,
    updates: UnboundedReceiver<VtUpdate>,
    shown: Sender<()>,
) {
    let mut shown = Some(shown);
    for update in block_on_stream(updates) {
        let (Some(shared), Some(attached)) = (shared.upgrade(), attached.upgrade()) else {
            return;
        };
        match update {
            VtUpdate::Frame => {
                if let Some(frame) = attached.vt.take_frame() {
                    *attached.last.lock() = Some(frame);
                    hand_on(&shared, host, terminal, &attached);
                    if let Some(shown) = shown.take() {
                        let _ = shown.send(());
                    }
                }
            }
            VtUpdate::Event(event) if matches!(event.as_ref(), EventKind::Closed) => {
                ended(&shared, host, terminal, &attached);
                return;
            }
            VtUpdate::Disconnected => {
                linked(&shared, host, terminal, &attached, false);
                if !reattach(&shared, host, terminal, &attached) {
                    return;
                }
            }
            VtUpdate::Event(_) | VtUpdate::Lagging => {}
        }
    }
}

/// Hands the app `terminal`'s last frame, packed over the one that went before it, unless it's
/// what went last. The frame that went is kept until this one is handed, so frames reach the
/// app in the order they were packed over each other.
pub(super) fn hand_on(shared: &Shared, host: DeviceId, terminal: &Handle, attached: &Attached) {
    let Some(frame) = attached.last.lock().clone() else {
        return;
    };
    let leads_elsewhere = (attached.grid.lock()).leads_elsewhere(frame.cols, frame.rows.len());
    let mut sent = attached.sent.lock();
    let before = match sent.as_ref() {
        Some((went, led)) if Arc::ptr_eq(went, &frame) && *led == leads_elsewhere => return,
        Some((went, _)) => Some(went.as_ref()),
        None => None,
    };
    let packed = packed::pack(&host, terminal, &frame, leads_elsewhere, before);
    *sent = Some((frame, leads_elsewhere));
    shared.feed.update(Update::Frame {
        host,
        terminal: terminal.clone(),
        packed,
    });
}

/// Attaches `terminal` again from where its engine is, once its stream ended, in control or
/// watching as it was: at once, then after a heartbeat and twice as long each time that fails, and
/// at once when it's woken, until the host takes the attach, the terminal is let go, or the phone
/// stops; false when the host has no such terminal any more, closed while this phone was away. The
/// host is asked only while it's connected, as its keeper alone dials it again: until then its
/// terminals stand offline.
fn reattach(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle, attached: &Attached) -> bool {
    let heartbeat = shared.config.heartbeat;
    let mut wait = heartbeat;
    while !attached.detached.load(Ordering::Acquire) {
        let Ok(services) = shared.services(host) else {
            return true;
        };
        if shared.connections.is_up(&host) {
            let grid = attached.grid.lock().size();
            let since = attached.vt.offset();
            let attaching = services
                .terminals
                .attach(terminal, super::attach_options(grid, since, false));
            if let Err(ClientError::Protocol(error)) = &attaching
                && error.code == ErrorCode::TerminalNotFound
            {
                ended(shared, host, terminal, attached);
                return false;
            }
            match shared.answer(host, attaching) {
                Ok(attachment) => {
                    *attached.view.lock() = attachment.view;
                    attached.vt.send(Command::Reattach {
                        typist: attachment.typist,
                        stream: attachment.stream,
                        size: attachment.record.size,
                    });
                    linked(shared, host, terminal, attached, true);
                    return true;
                }
                Err(error) => log::debug!("couldn't attach {terminal} again: {error}"),
            }
        } else {
            shared.stands(host, Service::Terminals, Stood::Offline);
        }
        if !shared.pause(wait, &attached.woken) {
            return true;
        }
        wait = (wait * 2).min(heartbeat * LONGEST_WAIT);
    }
    true
}

/// `terminal`'s stream is up, or isn't: the app is told, to say so over its screen and take no
/// keys meanwhile.
fn linked(shared: &Shared, host: DeviceId, terminal: &Handle, attached: &Attached, up: bool) {
    attached.linked.store(up, Ordering::Release);
    shared.feed.update(Update::TerminalLink {
        host,
        terminal: terminal.clone(),
        attached: up,
    });
}

/// `terminal` is closed on `host`, by another device or this one: it's let go here, and the
/// app told, so its screen leaves as a tab of a terminal closed elsewhere closes (D13).
fn ended(shared: &Shared, host: DeviceId, terminal: &Handle, attached: &Attached) {
    attached.detached.store(true, Ordering::Release);
    let key = (host, terminal.clone());
    let mut open = shared.terminals_open.attached.lock();
    if open
        .get(&key)
        .is_some_and(|kept| std::ptr::eq(kept.as_ref(), attached))
    {
        open.remove(&key);
    }
    drop(open);
    shared.feed.update(Update::TerminalClosed {
        host,
        terminal: terminal.clone(),
    });
}
