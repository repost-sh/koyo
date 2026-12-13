//! A host's terminals as the phone shows them (`docs/terminals.md` 10, `docs/remote.md` 6.3):
//! listed by worktree, opened with the host's own shell, and attached in control with the
//! phone's grid, each with a VT thread of its own (`koyo_term_session`). The terminal's size is
//! the daemon's to decide: it follows the device that typed last (D13), and a frame says when
//! that's another device, for the renderer to scale. Each frame the VT thread publishes, at
//! most once a display refresh and only when the screen changed, goes to the app packed
//! (`packed`). When the connection ends, an attached terminal attaches again from where its
//! engine is, calling the host again each heartbeat, then longer, until it can. One closed on
//! the host, by any device, is let go, and the app told (`Update::TerminalClosed`). From the
//! moment a connection ends until it's attached again it takes no keys, and the app is told
//! both (`Update::TerminalLink`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use crossbeam_channel::{RecvTimeoutError, Sender, bounded, never};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use futures::executor::block_on_stream;
use koyo_gateway_wire::DeviceId;
use koyo_term_engine::{Frame, KeyAction, chord};
use koyo_term_session::{Command, OwnedKey, Update as VtUpdate, Vt};
use koyo_term_wire::client::REQUEST_TIMEOUT;
use koyo_term_wire::{
    AttachMode, ClientError, ErrorCode, EventKind, Handle, Naming, OpenRequest, Place, Program,
    RequestBody, ResponseBody, Selector, Size, TerminalRecord, TerminalSummary, clamp_pin_cells,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::packed;
use crate::shared::Shared;
use crate::update::Update;

/// The longest the phone waits between tries to attach a terminal again, in heartbeats.
const LONGEST_WAIT: u32 = 12;

/// What the app does to a terminal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// Attaches it in control, in the phone's `grid`; its screens come as `Update::Frame`.
    Attach { grid: Size },
    /// Types `text`.
    Type { text: String },
    /// Presses the key `key` names, with the modifiers it names held: `esc`, `tab`, `up`,
    /// `ctrl+c`, `alt+b`.
    Key { key: String },
    /// Pastes `text`, which the daemon brackets as the program asked.
    Paste { text: String },
    /// Shows it in `grid` from now on, as the phone turns or its keyboard comes and goes.
    Resize { grid: Size },
    /// Lets it go; it runs on.
    Detach,
    /// Ends its process and forgets it; `force` skips the confirmation a live process asks for.
    Close { force: bool },
}

/// Does `act` to `terminal` on `host`.
pub fn act(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    act: Act,
) -> Result<(), PhoneError> {
    match act {
        Act::Attach { grid } => attach(shared, host, terminal, within(grid)),
        Act::Type { text } => input(shared, host, terminal, Command::Text(text)),
        Act::Key { key: written } => input(shared, host, terminal, key(&written)?),
        Act::Paste { text } => input(shared, host, terminal, Command::Paste(text)),
        Act::Resize { grid } => resize(shared, host, terminal, within(grid)),
        Act::Detach => detach(shared, host, terminal),
        Act::Close { force } => close(shared, host, terminal, force),
    }
}

/// The phone's `grid`, each side within `PIN_CELLS`, which the daemon holds every size to: a
/// view laid out narrower or shorter than two cells shows the corner of a terminal of two.
fn within(grid: Size) -> Size {
    let (cols, rows) = clamp_pin_cells(grid.cols, grid.rows);
    Size { cols, rows, ..grid }
}

/// A terminal attached.
struct Attached {
    vt: Vt,
    /// Where the connection numbers it.
    index: Mutex<u32>,
    /// The grid the phone shows it in, as it attached and last resized.
    grid: Mutex<Size>,
    /// The last frame the VT thread published, packed again when only the lead changed.
    last: Mutex<Option<Arc<Frame>>>,
    /// What went to the app last, so nothing that didn't change goes again.
    sent: Mutex<Vec<u8>>,
    detached: AtomicBool,
    /// Whether its connection is up: false from the moment it ended until it's attached again.
    linked: AtomicBool,
}

/// The terminals attached, by host.
#[derive(Default)]
pub struct Terminals {
    attached: Mutex<HashMap<(DeviceId, Handle), Arc<Attached>>>,
}

impl Terminals {
    /// Lets the terminals attached on `host` go: it was removed.
    pub fn forget(&self, host: &DeviceId) {
        self.attached.lock().retain(|(on, _), attached| {
            let keep = on != host;
            if !keep {
                attached.detached.store(true, Ordering::Release);
            }
            keep
        });
    }

    fn get(&self, host: DeviceId, terminal: &Handle) -> Result<Arc<Attached>, PhoneError> {
        (self.attached.lock().get(&(host, terminal.clone())))
            .map(Arc::clone)
            .ok_or_else(|| PhoneError::NotAttached(terminal.clone()))
    }
}

/// `host`'s terminals, in `worktree` or in all of them, each with the worktree it's in.
pub fn list(
    shared: &Arc<Shared>,
    host: DeviceId,
    worktree: Option<PathBuf>,
) -> Result<Vec<TerminalSummary>, PhoneError> {
    let services = shared.services(host)?;
    let body = RequestBody::ListTerminals {
        worktree: worktree.map(Selector::Path),
        status: None,
    };
    match shared.answer(host, services.terminals.request(body))? {
        ResponseBody::Terminals { terminals } => Ok(terminals),
        other => Err(unexpected(&other)),
    }
}

/// A new terminal in `worktree` on `host`: the host's shell, which the host names.
pub fn open(
    shared: &Arc<Shared>,
    host: DeviceId,
    worktree: PathBuf,
) -> Result<TerminalRecord, PhoneError> {
    let services = shared.services(host)?;
    let request = OpenRequest::new(
        Place::worktree(Selector::Path(worktree)),
        Naming::Shell,
        Program::Shell,
    );
    match shared.answer(host, services.terminals.request(RequestBody::Open(request)))? {
        ResponseBody::Opened { terminal, .. } => Ok(*terminal),
        other => Err(unexpected(&other)),
    }
}

/// Attaches `terminal` on `host` in control, in a `grid` of the phone's, and returns once its
/// first screen is in, so what's typed after has a screen to go to: its frames go to the app
/// from now on. One already attached is resized to `grid`.
fn attach(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    grid: Size,
) -> Result<(), PhoneError> {
    if shared.terminals_open.get(host, terminal).is_ok() {
        return resize(shared, host, terminal, grid);
    }
    let services = shared.services(host)?;
    let attaching = services
        .terminals
        .attach(terminal, grid, AttachMode::Control, None);
    let attachment = shared.answer(host, attaching)?;
    let (updates, received) = unbounded();
    let vt = Vt::start(
        terminal.as_str(),
        attachment.index,
        attachment.connection,
        attachment.stream,
        updates,
    )
    .map_err(|error| PhoneError::Failed(error.to_string()))?;
    let attached = Arc::new(Attached {
        vt,
        index: Mutex::new(attachment.index),
        grid: Mutex::new(grid),
        last: Mutex::new(None),
        sent: Mutex::new(Vec::new()),
        detached: AtomicBool::new(false),
        linked: AtomicBool::new(true),
    });
    let following = (Arc::downgrade(shared), Arc::downgrade(&attached));
    (shared.terminals_open.attached.lock()).insert((host, terminal.clone()), attached);
    let handle = terminal.clone();
    let (shown, first) = bounded(1);
    std::thread::Builder::new()
        .name("phone-terminal".into())
        .spawn(move || follow(&following.0, host, &handle, &following.1, received, shown))
        .map_err(|error| PhoneError::Failed(error.to_string()))?;
    match first.recv_timeout(REQUEST_TIMEOUT) {
        Ok(()) => Ok(()),
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
            Err(PhoneError::NoAnswer)
        }
    }
}

/// Hands `command` to `terminal`'s VT thread: text, a key or a paste. Refused while its
/// connection is down and it's being attached again, as the Mac's terminal takes no keys while
/// it can't reach its host: what's typed then would go nowhere.
fn input(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
    command: Command,
) -> Result<(), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    if !attached.linked.load(Ordering::Acquire) {
        return Err(PhoneError::NotAttached(terminal.clone()));
    }
    attached.vt.send(command);
    Ok(())
}

/// The key `written` names, with the modifiers held for it: `esc`, `tab`, `up`, `ctrl+c`,
/// `alt+b`, as the engine reads a chord.
fn key(written: &str) -> Result<Command, PhoneError> {
    let chord = chord(written).ok_or_else(|| PhoneError::NoKey(written.to_owned()))?;
    Ok(Command::Key(OwnedKey {
        key: chord.key,
        action: KeyAction::Press,
        mods: chord.mods,
        consumed_mods: chord.consumed_mods,
        text: chord.text,
        unshifted: chord.unshifted,
    }))
}

/// Shows `terminal` in `grid` from now on, as the phone turns or its keyboard comes and goes:
/// the daemon is told, and takes it when the phone leads the size.
fn resize(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    grid: Size,
) -> Result<(), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    *attached.grid.lock() = grid;
    let services = shared.services(host)?;
    let body = RequestBody::Resize {
        handle: terminal.clone(),
        size: grid,
    };
    shared.answer(host, services.terminals.request(body))?;
    hand_on(shared, host, terminal, &attached);
    Ok(())
}

/// Lets `terminal` go; it keeps running on the host.
fn detach(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle) -> Result<(), PhoneError> {
    let attached = (shared.terminals_open.attached.lock())
        .remove(&(host, terminal.clone()))
        .ok_or_else(|| PhoneError::NotAttached(terminal.clone()))?;
    attached.detached.store(true, Ordering::Release);
    let index = *attached.index.lock();
    shared.services(host)?.terminals.detach(terminal, index);
    Ok(())
}

/// Ends `terminal`'s process and forgets it; `force` skips the confirmation a live process asks
/// for.
fn close(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    force: bool,
) -> Result<(), PhoneError> {
    if let Some(attached) =
        (shared.terminals_open.attached.lock()).remove(&(host, terminal.clone()))
    {
        attached.detached.store(true, Ordering::Release);
    }
    let services = shared.services(host)?;
    let body = RequestBody::Close {
        handle: terminal.clone(),
        force,
    };
    shared
        .answer(host, services.terminals.request(body))
        .map(drop)
}

/// Follows what `terminal`'s VT thread says until it's detached or the phone stops, and says
/// on `shown` when its first screen is in.
fn follow(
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

/// Hands the app `terminal`'s last frame, packed, unless it's what went last.
fn hand_on(shared: &Shared, host: DeviceId, terminal: &Handle, attached: &Attached) {
    let Some(frame) = attached.last.lock().clone() else {
        return;
    };
    let grid = *attached.grid.lock();
    let leads_elsewhere = frame.cols != grid.cols || frame.rows.len() != usize::from(grid.rows);
    let packed = packed::pack(&host, terminal, &frame, leads_elsewhere);
    {
        let mut sent = attached.sent.lock();
        if *sent == packed {
            return;
        }
        sent.clone_from(&packed);
    }
    shared.feed.update(Update::Frame {
        host,
        terminal: terminal.clone(),
        packed,
    });
}

/// Attaches `terminal` again from where its engine is, once its connection ended: the host is
/// called again each heartbeat, then twice as long each time, until it takes the attach, the
/// terminal is let go, or the phone stops; false when the host has no such terminal any more,
/// closed while this phone was away.
fn reattach(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle, attached: &Attached) -> bool {
    let heartbeat = shared.config.heartbeat;
    let mut wait = heartbeat;
    while !attached.detached.load(Ordering::Acquire) && shared.pause(wait, &never()) {
        let Ok(services) = shared.services(host) else {
            return true;
        };
        let grid = *attached.grid.lock();
        let since = attached.vt.offset();
        let attaching = services
            .terminals
            .attach(terminal, grid, AttachMode::Control, since);
        if let Err(ClientError::Protocol(error)) = &attaching
            && error.code == ErrorCode::TerminalNotFound
        {
            ended(shared, host, terminal, attached);
            return false;
        }
        match shared.answer(host, attaching) {
            Ok(attachment) => {
                *attached.index.lock() = attachment.index;
                attached.vt.send(Command::Reattach {
                    index: attachment.index,
                    connection: attachment.connection,
                    stream: attachment.stream,
                });
                linked(shared, host, terminal, attached, true);
                return true;
            }
            Err(error) => log::debug!("couldn't attach {terminal} again: {error}"),
        }
        wait = (wait * 2).min(heartbeat * LONGEST_WAIT);
    }
    true
}

/// `terminal`'s connection is up, or isn't: the app is told, to say so over its screen and take
/// no keys meanwhile.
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

fn unexpected(body: &ResponseBody) -> PhoneError {
    PhoneError::Failed(format!(
        "the terminal daemon answered something else: {body:?}"
    ))
}
