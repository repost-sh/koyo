//! A host's terminals as the phone shows them: listed by worktree, opened with the host's own
//! shell, and attached in control with the phone's grid, each with a VT thread of its own
//! (`koyo_term_session`) and a stream of its own, which carries its keys and its size. The
//! terminal's size is the daemon's to decide: it follows whichever view focused or typed into it
//! last, keeping that size after the view leaves until another view focuses it, and a frame says
//! when another size is active, for the renderer to scale. Each frame the VT thread
//! publishes, at most once a display refresh and only when the screen changed, goes to the app
//! packed (`packed`). When its stream ends, an attached terminal attaches again from where its
//! engine is: at once while its host is connected, and as soon as it's connected again, or its
//! daemon reached again, else; again after a heartbeat, then longer, while that fails. One closed on
//! the host, by any device, is let go, and the app told (`Update::TerminalClosed`). From the
//! moment its stream ends until it's attached again it takes no keys, and the app is told both
//! (`Update::TerminalLink`). The app turns its wheel as the Mac's wheel turns over a terminal,
//! through the VT thread's own (`Command::Wheel`), and clicks a cell as the Mac's click does
//! (`Command::Mouse`). A terminal a split tab keeps in a pane is watched: attached, as every view
//! is, in control, but sizing it nor typing in it until its page takes it, its frames at the size
//! another device leads; its page takes it on the stream it has, sizing it to the page's grid and
//! leading, and, let go while it's watched, is watched still, on the same stream.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
use futures::channel::mpsc::unbounded;
use koyo_pool_api::DeviceId;
use koyo_term_api::client::REQUEST_TIMEOUT;
use koyo_term_api::{
    AttachOptions, Handle, OpenRequest, Place, Program, Selector, Size, TerminalRecord,
    TerminalSummary, clamp_pin_cells,
};
use koyo_term_engine::{Frame, GridPoint, KeyAction, chord};
use koyo_term_session::{Command, OwnedKey, Vt};
use parking_lot::Mutex;

use crate::error::PhoneError;
use crate::panes;
use crate::request::Answer;
use crate::shared::Shared;

mod act;
mod colours;
mod following;
mod page;
mod pointer;

pub use act::Act;
use following::{follow, hand_on};
use page::PageGrid;
pub use pointer::SelectUnit;
use pointer::{clear_selection, click, copy, select, wheel};

/// Does `act` to `terminal` on `host`.
pub fn act(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    act: Act,
) -> Result<Answer, PhoneError> {
    if matches!(act, Act::Copy) {
        return copy(shared, host, terminal).map(Answer::Text);
    }
    match act {
        Act::Attach { grid } => attach(shared, host, terminal, within(grid)),
        Act::Type { text } => input(shared, host, terminal, Command::Text(text)),
        Act::Key { key: written } => input(shared, host, terminal, key(&written)?),
        Act::Paste { text } => input(shared, host, terminal, Command::Paste(text)),
        Act::Wheel { rows, col, row } => {
            wheel(shared, host, terminal, rows, GridPoint { col, row })
        }
        Act::Click { col, row } => click(shared, host, terminal, GridPoint { col, row }),
        Act::Select {
            anchor_col,
            anchor_row,
            head_col,
            head_row,
            unit,
        } => select(
            shared,
            host,
            terminal,
            GridPoint {
                col: anchor_col,
                row: anchor_row,
            },
            GridPoint {
                col: head_col,
                row: head_row,
            },
            unit,
        ),
        Act::ClearSelection => clear_selection(shared, host, terminal),
        Act::Lead => input(shared, host, terminal, Command::Lead),
        Act::Resize { grid } => resize(shared, host, terminal, within(grid)),
        Act::Detach => detach(shared, host, terminal),
        Act::Watch => watch(shared, host, terminal),
        Act::Unwatch => unwatch(shared, host, terminal),
        Act::Close => close(shared, host, terminal),
        Act::Copy => Ok(()),
    }
    .map(|()| Answer::Done)
}

/// `color`, 0xRRGGBB.
/// The phone's `grid`, each side within `PIN_CELLS`, which the daemon holds every size to: a
/// view laid out narrower or shorter than two cells shows the corner of a terminal of two.
fn within(grid: Size) -> Size {
    let (cols, rows) = clamp_pin_cells(grid.cols, grid.rows);
    Size { cols, rows, ..grid }
}

/// A terminal attached.
struct Attached {
    vt: Vt,
    /// Which of the terminal's views the client knows it as, which lets it go.
    view: Mutex<u64>,
    /// The grid its page shows it in, as the page took it and last resized it; none while it's
    /// only watched.
    grid: Mutex<PageGrid>,
    /// Whether a split tab watches it, which keeps it attached once its page lets it go.
    watched: AtomicBool,
    /// The last frame the VT thread published, packed again when only the lead changed.
    last: Mutex<Option<Arc<Frame>>>,
    /// The frame that went to the app last and whether another device led it: the next packs
    /// only the rows that changed since, and the same again doesn't go.
    sent: Mutex<Option<(Arc<Frame>, bool)>>,
    detached: AtomicBool,
    /// Whether its stream is up: false from the moment it ended until it's attached again.
    linked: AtomicBool,
    /// Has it attached again at once while its stream is down.
    wake: Sender<()>,
    /// What `wake` wakes.
    woken: Receiver<()>,
}

/// The terminals attached, by host, and what they're drawn in.
#[derive(Default)]
pub struct Terminals {
    attached: Mutex<HashMap<(DeviceId, Handle), Arc<Attached>>>,
    colours: colours::Colours,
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

    /// Has each terminal attached on `host` whose stream is down attached again at once.
    fn wake(&self, host: DeviceId) {
        let attached = self.attached.lock();
        for (_, attached) in attached.iter().filter(|((on, _), _)| *on == host) {
            let _ = attached.wake.try_send(());
        }
    }

    fn get(&self, host: DeviceId, terminal: &Handle) -> Result<Arc<Attached>, PhoneError> {
        (self.attached.lock().get(&(host, terminal.clone())))
            .map(Arc::clone)
            .ok_or_else(|| PhoneError::NotAttached(terminal.clone()))
    }
}

/// `host`'s connection is up again, or its terminal daemon reached again: each terminal attached
/// there whose stream is down is attached again at once.
pub fn wake(shared: &Shared, host: DeviceId) {
    shared.terminals_open.wake(host);
}

/// `host`'s terminals, each with the worktree it's in.
pub fn list(shared: &Arc<Shared>, host: DeviceId) -> Result<Vec<TerminalSummary>, PhoneError> {
    let services = shared.services(host)?;
    let listed = (services.terminals.connection_now())
        .and_then(|daemon| daemon.list_terminals(None));
    shared.answer(host, listed)
}

/// A new terminal in `worktree` on `host`: the host's shell. When a Mac
/// manages `worktree` and is reachable, also asks its app to show a tab for the terminal out of
/// sight so desktop reflects it even if it had not yet attached to `koyo-termd`.
pub fn open(
    shared: &Arc<Shared>,
    host: DeviceId,
    worktree: PathBuf,
) -> Result<TerminalRecord, PhoneError> {
    let services = shared.services(host)?;
    let request = OpenRequest::new(
        Place::worktree(Selector::Path(worktree.clone())),
        Program::Shell,
    );
    let opened = (services.terminals.connection_now()).and_then(|daemon| daemon.open(&request));
    let record = shared.answer(host, opened)?;
    if let Some(mac) = crate::macs::mac_of_path(shared, host, &worktree) {
        let shared = Arc::clone(shared);
        let handle = record.handle.clone();
        let _ = std::thread::Builder::new()
            .name("phone-reveal-terminal".into())
            .spawn(move || {
                panes::reveal_terminal(&shared, mac, &worktree, &handle);
            });
    }
    Ok(record)
}

/// How a view in `grid`, when its page shows it, attaches: sized to it and claiming lead when
/// `lead`; watched, at no size of its own, leading nothing.
fn attach_options(grid: Option<Size>, since: Option<u64>, lead: bool) -> AttachOptions {
    AttachOptions::new(grid, since).with_lead(lead && grid.is_some())
}

/// Shows `terminal` on `host` in its page, in a `grid` of the phone's, leading, and returns once
/// its first screen is in, so what's typed after has a screen to go to: its frames go to the app
/// from now on. One attached already, by its page or watched, is sized to `grid` on the stream it
/// has and takes the lead.
fn attach(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    grid: Size,
) -> Result<(), PhoneError> {
    let Ok(attached) = shared.terminals_open.get(host, terminal) else {
        return start(shared, host, terminal, Some(grid), false);
    };
    attached.grid.lock().resize(grid);
    attached.vt.send(Command::Resize(grid));
    attached.vt.send(Command::Lead);
    hand_on(shared, host, terminal, &attached);
    Ok(())
}

/// Watches `terminal` on `host`, attaching it unless it's attached already, and returns once its
/// first screen is in.
fn watch(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle) -> Result<(), PhoneError> {
    match shared.terminals_open.get(host, terminal) {
        Ok(attached) => {
            attached.watched.store(true, Ordering::Release);
            Ok(())
        }
        Err(_) => start(shared, host, terminal, None, true),
    }
}

/// Attaches `terminal` on `host`, shown in its page in `grid` or watched, `watched` or not, with a
/// VT thread of its own, and returns once its first screen is in.
fn start(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    grid: Option<Size>,
    watched: bool,
) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let attaching = services
        .terminals
        .attach(terminal, attach_options(grid, None, true));
    let attachment = shared.answer(host, attaching)?;
    let (updates, received) = unbounded();
    let colors = shared.terminals_open.colors(host);
    let vt = Vt::start(
        terminal.as_str(),
        attachment.typist,
        attachment.stream,
        colors,
        updates,
    )
    .map_err(|error| PhoneError::Failed(error.to_string()))?;
    let (wake, woken) = bounded(1);
    let attached = Arc::new(Attached {
        vt,
        view: Mutex::new(attachment.view),
        grid: Mutex::new(PageGrid::new(grid)),
        watched: AtomicBool::new(watched),
        last: Mutex::new(None),
        sent: Mutex::new(None),
        detached: AtomicBool::new(false),
        linked: AtomicBool::new(true),
        wake,
        woken,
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

/// `terminal` attached on `host` and shown in its page, taking input, with the grid the page
/// shows it in: refused while it's only watched, and while its stream is down and it's being
/// attached again, as the Mac's terminal takes no keys while it can't reach its host: what's
/// typed then would go nowhere.
fn taking(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
) -> Result<(Arc<Attached>, Size), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    let grid = attached.grid.lock().size();
    match grid {
        Some(grid) if attached.linked.load(Ordering::Acquire) => Ok((attached, grid)),
        _ => Err(PhoneError::NotAttached(terminal.clone())),
    }
}

/// Hands `command` to `terminal`'s VT thread: text, a key or a paste.
fn input(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
    command: Command,
) -> Result<(), PhoneError> {
    taking(shared, host, terminal)?.0.vt.send(command);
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

/// Shows `terminal`, shown in its page, in `grid` from now on, as the phone turns or its
/// keyboard comes and goes: its stream tells the daemon, which takes it when the phone leads the
/// size. While the stream is down, the terminal is attached again in `grid`.
fn resize(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
    grid: Size,
) -> Result<(), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    let mut held = attached.grid.lock();
    if held.size().is_none() {
        return Err(PhoneError::NotAttached(terminal.clone()));
    }
    held.resize(grid);
    drop(held);
    attached.vt.send(Command::Resize(grid));
    hand_on(shared, host, terminal, &attached);
    Ok(())
}

/// Its page lets `terminal` go: watched, it's watched still, on the stream it has, at the size it
/// last led, until another device leads it; else it's let go, and keeps running on the host.
fn detach(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle) -> Result<(), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    if attached.watched.load(Ordering::Acquire) {
        *attached.grid.lock() = PageGrid::default();
        hand_on(shared, host, terminal, &attached);
        return Ok(());
    }
    let_go(shared, host, terminal)
}

/// Watches `terminal` no more: let go unless its page shows it.
fn unwatch(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle) -> Result<(), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    attached.watched.store(false, Ordering::Release);
    if attached.grid.lock().size().is_some() {
        return Ok(());
    }
    let_go(shared, host, terminal)
}

/// Lets `terminal` go; it keeps running on the host.
fn let_go(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle) -> Result<(), PhoneError> {
    let attached = (shared.terminals_open.attached.lock())
        .remove(&(host, terminal.clone()))
        .ok_or_else(|| PhoneError::NotAttached(terminal.clone()))?;
    attached.detached.store(true, Ordering::Release);
    let view = *attached.view.lock();
    shared.services(host)?.terminals.detach(terminal, view);
    Ok(())
}

/// Ends `terminal`'s process and forgets it.
fn close(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle) -> Result<(), PhoneError> {
    if let Some(attached) =
        (shared.terminals_open.attached.lock()).remove(&(host, terminal.clone()))
    {
        attached.detached.store(true, Ordering::Release);
    }
    let services = shared.services(host)?;
    let closed =
        (services.terminals.connection_now()).and_then(|daemon| daemon.close_terminal(terminal));
    shared.answer(host, closed)
}

#[cfg(test)]
mod tests;
