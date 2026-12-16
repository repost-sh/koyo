//! A host's terminals as the phone shows them: listed by worktree, opened with the host's own
//! shell, and attached in control with the phone's grid, each with a VT thread of its own
//! (`koyo_term_session`) and a stream of its own, which carries its keys and its size. The
//! terminal's size is the daemon's to decide: it follows the device that typed last (D13), and
//! a frame says when that's another device, for the renderer to scale. Each frame the VT thread
//! publishes, at most once a display refresh and only when the screen changed, goes to the app
//! packed (`packed`). When its stream ends, an attached terminal attaches again from where its
//! engine is, calling the host again each heartbeat, then longer, until it can. One closed on
//! the host, by any device, is let go, and the app told (`Update::TerminalClosed`). From the
//! moment its stream ends until it's attached again it takes no keys, and the app is told both
//! (`Update::TerminalLink`). The app turns its wheel as the Mac's wheel turns over a terminal,
//! through the VT thread's own (`Command::Wheel`), and clicks a cell as the Mac's click does
//! (`Command::Mouse`). A terminal a card shows is watched: attached
//! as an observer, which never sizes it nor types in it, its frames at the size another device
//! leads; its page takes it in control and, let go while it's watched, gives control back, both
//! on a stream attached anew from where its engine is.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::{RecvTimeoutError, bounded};
use futures::channel::mpsc::unbounded;
use koyo_app_api::TerminalColors;
use koyo_pool_api::DeviceId;
use koyo_term_api::client::REQUEST_TIMEOUT;
use koyo_term_api::{
    AttachMode, Handle, Naming, OpenRequest, Place, Program, Selector, Size, TerminalRecord,
    TerminalSummary, clamp_pin_cells,
};
use koyo_term_engine::{Frame, GridPoint, KeyAction, Rgb, chord};
use koyo_term_session::{Colors, Command, OwnedKey, Vt};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::panes;
use crate::request::Answer;
use crate::shared::Shared;

mod following;
mod pointer;

use following::{follow, hand_on};
pub use pointer::SelectUnit;
use pointer::{clear_selection, click, copy, select, wheel};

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
    /// Pastes `text`, which the daemon brackets as the program asked, at the bottom of its
    /// screen, as the Mac's paste is.
    Paste { text: String },
    /// Turns the wheel `rows` rows, negative being up, over the cell at `col` and `row` of the
    /// grid drawn, as the Mac's wheel turns over a terminal: a program that tracks the mouse is
    /// told of it at that cell, a full-screen one that doesn't is sent arrow keys, and otherwise
    /// the screen scrolls through the history, back to the bottom once something is typed.
    Wheel { rows: i32, col: u16, row: u16 },
    /// Clicks the cell at `col` and `row` of the grid drawn, as a tap on a program that tracks
    /// the mouse does: it's told of the left button pressed and let go there, as it asked to be,
    /// as the Mac's click tells it. A program that doesn't track the mouse is told nothing.
    Click { col: u16, row: u16 },
    /// Selects text from `(anchor_col, anchor_row)` to `(head_col, head_row)` on the grid drawn.
    Select {
        anchor_col: u16,
        anchor_row: u16,
        head_col: u16,
        head_row: u16,
        unit: SelectUnit,
    },
    /// Clears any active text selection on the terminal's screen.
    ClearSelection,
    /// Copies the currently selected text from the terminal's engine; answered with `Answer::Text`.
    Copy,
    /// Makes this phone's view lead the terminal's size and theme without writing to its program.
    Lead,
    /// Shows it in `grid` from now on, as the phone turns or its keyboard comes and goes.
    Resize { grid: Size },
    /// Draws its text and ground in `colors` from now on, where its program sets none: the pair
    /// of a Mac's look for the phone's appearance (`Update::Look`), tinted as the Mac draws it.
    Colors { colors: TerminalColors },
    /// Lets it go; it runs on. Watched, it's watched still, and gives control back.
    Detach,
    /// Watches it without taking control, as a card shows it: attached as an observer, which
    /// never sizes it nor types in it, its screens at the size another device leads coming as
    /// `Update::Frame`. Attached already, it stays as it is, and stays attached once let go.
    Watch,
    /// Watches it no more; let go unless it's attached in control.
    Unwatch,
    /// Ends its process and forgets it, whatever runs in it.
    Close,
}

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
        Act::Colors { colors } => {
            let (foreground, background) = (rgb(colors.foreground), rgb(colors.background));
            let attached = shared.terminals_open.get(host, terminal)?;
            attached.vt.send(Command::Colors(Colors { foreground, background }));
            Ok(())
        }
        Act::Detach => detach(shared, host, terminal),
        Act::Watch => watch(shared, host, terminal),
        Act::Unwatch => unwatch(shared, host, terminal),
        Act::Close => close(shared, host, terminal),
        Act::Copy => Ok(()),
    }
    .map(|()| Answer::Done)
}

/// `color`, 0xRRGGBB.
fn rgb(color: u32) -> Rgb {
    let [_, red, green, blue] = color.to_be_bytes();
    Rgb::from([red, green, blue])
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
    /// Which of the terminal's views the client knows it as, which lets it go.
    view: Mutex<u64>,
    /// The grid the phone shows it in, as it attached in control and last resized; `None` while
    /// it's only watched.
    grid: Mutex<Option<Size>>,
    /// Whether a card watches it, which keeps it attached once its page lets it go.
    watched: AtomicBool,
    /// The last frame the VT thread published, packed again when only the lead changed.
    last: Mutex<Option<Arc<Frame>>>,
    /// The frame that went to the app last and whether another device led it: the next packs
    /// only the rows that changed since, and the same again doesn't go.
    sent: Mutex<Option<(Arc<Frame>, bool)>>,
    detached: AtomicBool,
    /// Whether its stream is up: false from the moment it ended until it's attached again.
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
    let worktree = worktree.map(Selector::Path);
    let listed = (services.terminals.connection_now())
        .and_then(|daemon| daemon.list_terminals(worktree.as_ref(), &[]));
    shared.answer(host, listed)
}

/// A new terminal in `worktree` on `host`: the host's shell, which the host names. When a Mac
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
        Naming::Shell,
        Program::Shell,
    );
    let opened = (services.terminals.connection_now()).and_then(|daemon| daemon.open(&request));
    let record = shared.answer(host, opened).map(|(terminal, _)| terminal)?;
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

/// How a view in `grid` attaches: in control, or, with none, as an observer.
fn mode(grid: Option<Size>) -> AttachMode {
    if grid.is_some() {
        AttachMode::Control
    } else {
        AttachMode::Observe
    }
}

/// Attaches `terminal` on `host` in control, in a `grid` of the phone's, and returns once its
/// first screen is in, so what's typed after has a screen to go to: its frames go to the app
/// from now on. One already attached in control is resized to `grid`, and one watched taken in
/// control.
fn attach(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    grid: Size,
) -> Result<(), PhoneError> {
    match shared.terminals_open.get(host, terminal) {
        Ok(attached) if attached.grid.lock().is_some() => resize(shared, host, terminal, grid),
        Ok(attached) => switch(shared, host, terminal, &attached, Some(grid)),
        Err(_) => start(shared, host, terminal, Some(grid), false),
    }
}

/// Watches `terminal` on `host`, attaching it as an observer unless it's attached already, and
/// returns once its first screen is in.
fn watch(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle) -> Result<(), PhoneError> {
    match shared.terminals_open.get(host, terminal) {
        Ok(attached) => {
            attached.watched.store(true, Ordering::Release);
            Ok(())
        }
        Err(_) => start(shared, host, terminal, None, true),
    }
}

/// Attaches `terminal` on `host` as `grid` says, in control or as an observer, `watched` or not,
/// with a VT thread of its own, and returns once its first screen is in.
fn start(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    grid: Option<Size>,
    watched: bool,
) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let attaching = services.terminals.attach(terminal, grid, mode(grid), None);
    let attachment = shared.answer(host, attaching)?;
    let (updates, received) = unbounded();
    let base = koyo_term_look::DARK;
    let colors = Colors {
        foreground: Rgb::from(base.foreground),
        background: Rgb::from(base.background),
    };
    let vt = Vt::start(terminal.as_str(), attachment.typist, attachment.stream, colors, updates)
        .map_err(|error| PhoneError::Failed(error.to_string()))?;
    let attached = Arc::new(Attached {
        vt,
        view: Mutex::new(attachment.view),
        grid: Mutex::new(grid),
        watched: AtomicBool::new(watched),
        last: Mutex::new(None),
        sent: Mutex::new(None),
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

/// Attaches `attached`, `terminal` on `host`, anew as `grid` says, in control or as an observer,
/// from where its engine is, its VT thread going on with the new stream; the view it had is let
/// go once the new one is in.
fn switch(
    shared: &Arc<Shared>,
    host: DeviceId,
    terminal: &Handle,
    attached: &Attached,
    grid: Option<Size>,
) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let since = attached.vt.offset();
    let attaching = services.terminals.attach(terminal, grid, mode(grid), since);
    let attachment = shared.answer(host, attaching)?;
    let before = std::mem::replace(&mut *attached.view.lock(), attachment.view);
    *attached.grid.lock() = grid;
    attached.vt.send(Command::Reattach {
        typist: attachment.typist,
        stream: attachment.stream,
        size: attachment.record.size,
    });
    services.terminals.detach(terminal, before);
    hand_on(shared, host, terminal, attached);
    Ok(())
}

/// `terminal` attached on `host` in control, taking input, with the grid the phone shows it in:
/// refused while it's only watched, and while its stream is down and it's being attached again,
/// as the Mac's terminal takes no keys while it can't reach its host: what's typed then would go
/// nowhere.
fn taking(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
) -> Result<(Arc<Attached>, Size), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    let grid = *attached.grid.lock();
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

/// Shows `terminal`, attached in control, in `grid` from now on, as the phone turns or its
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
    if held.is_none() {
        return Err(PhoneError::NotAttached(terminal.clone()));
    }
    *held = Some(grid);
    drop(held);
    attached.vt.send(Command::Resize(grid));
    hand_on(shared, host, terminal, &attached);
    Ok(())
}

/// Lets `terminal`'s control go: watched, it's watched still, as an observer; else it's let go,
/// and keeps running on the host.
fn detach(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle) -> Result<(), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    if attached.watched.load(Ordering::Acquire) {
        if attached.grid.lock().is_none() {
            return Ok(());
        }
        return switch(shared, host, terminal, &attached, None);
    }
    let_go(shared, host, terminal)
}

/// Watches `terminal` no more: let go unless it's attached in control.
fn unwatch(shared: &Arc<Shared>, host: DeviceId, terminal: &Handle) -> Result<(), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    attached.watched.store(false, Ordering::Release);
    if attached.grid.lock().is_some() {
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
