//! The VT thread: one per terminal view, owning the view's engine. It restores the engine from
//! the daemon's snapshot, feeds it the output that follows, turns the view's keys, mouse and
//! wheel into the bytes the program reads, and publishes an owned frame for the view at most
//! once per display refresh, however fast output arrives, and none while the view is out of
//! sight. It reads the view's own stream, and what the session hears of the terminal, as they
//! come. A view whose stream ended keeps its thread and engine, and attaches again from where
//! the engine is (`stream`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, never, select};
use futures::channel::mpsc::UnboundedSender;
use koyo_term_api::client::Typist;
use koyo_term_api::{ClientKind, EventKind, Size};
use koyo_term_engine::{
    Effect, Engine, Frame, Geometry, GridPoint, KeyAction, MouseInput, OptionAsAlt, Rgb, Scroll,
    SelectUnit,
};
use parking_lot::Mutex;

use crate::client::{Feed, Stream};
use crate::keys::OwnedKey;

/// The most often a frame goes out: a 120 Hz display's refresh.
const FRAME_INTERVAL: Duration = Duration::from_micros(8_333);
/// How long a program may hold the screen still (synchronized output) before it's shown
/// regardless.
const RENDER_HOLD_LIMIT: Duration = Duration::from_secs(1);
/// History a view's engine keeps when it starts afresh, by the kind of client it's a view of:
/// a phone's, what a phone can spare for each terminal it shows; any other's, Ghostty's default.
/// One restored from the daemon's snapshot keeps the daemon's.
pub(crate) fn history(kind: ClientKind) -> usize {
    match kind {
        ClientKind::Mobile => 4 << 20,
        ClientKind::App | ClientKind::Relay | ClientKind::Cli | ClientKind::Koyo => 50 << 20,
    }
}

/// What the view asks of its VT thread.
pub enum Command {
    Key(OwnedKey),
    /// Text an input method committed, or a typed character the platform composed.
    Text(String),
    Mouse(MouseInput, Geometry),
    /// The wheel, in rows, negative being up, at a cell, with the modifiers held.
    Wheel {
        rows: i32,
        at: MouseInput,
        geometry: Geometry,
    },
    Scroll(Scroll),
    Select {
        anchor: GridPoint,
        head: GridPoint,
        unit: SelectUnit,
        rectangle: bool,
    },
    ClearSelection,
    /// The selected text, sent back on the channel.
    Copy(Sender<Option<String>>),
    /// Text pasted, which the daemon brackets as the program asked, at the bottom of the screen
    /// with nothing selected, as what's typed goes. It goes from here so it reaches the program
    /// in order with the keys around it.
    Paste(String),
    /// The view's new size, which sizes the terminal while the view leads. It goes on the
    /// view's stream from here, in order with what's typed around it.
    Resize(Size),
    /// Makes this view lead the terminal's size and theme without writing to its program.
    Lead,
    Focus(bool),
    /// The terminal's default colours from now on, as the view's look changed.
    Colors(Colors),
    OptionAsAlt(OptionAsAlt),
    /// Whether a person can see the view. Out of sight, the engine takes the output in as ever
    /// and no frame is made of it; seen again, one goes out at once.
    Seen(bool),
    /// The terminal attached again, typed into through `typist`, its stream `stream` starting
    /// where the engine is, or with a snapshot, at `size`.
    Reattach { typist: Typist, stream: Feed, size: Size },
}

/// What the VT thread tells its view.
#[derive(Debug)]
pub enum Update {
    /// A new frame waits in the slot.
    Frame,
    Event(Box<EventKind>),
    /// The program sent the daemon nothing new since the stream fell behind; a snapshot is
    /// on its way.
    Lagging,
    Disconnected,
}

/// A terminal's default colours: what the program's text and the cells it leaves are drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub foreground: Rgb,
    pub background: Rgb,
}

/// The view's side of its VT thread.
pub struct Vt {
    commands: Sender<Command>,
    slot: Arc<Slot>,
}

struct Slot {
    frame: Mutex<Option<Arc<Frame>>>,
    /// An `Update::Frame` is on its way and the view hasn't taken the frame yet.
    signalled: AtomicBool,
    /// The next offset of the terminal's output the engine hasn't seen, once there's an
    /// engine.
    offset: Mutex<Option<u64>>,
}

impl Vt {
    /// Starts the thread for the terminal attached, typed into through `typist`, its stream
    /// `stream`, drawn in `colors` from its first frame.
    pub fn start(
        name: &str,
        typist: Typist,
        stream: Feed,
        colors: Colors,
        updates: UnboundedSender<Update>,
    ) -> std::io::Result<Vt> {
        let (commands, received) = crossbeam_channel::unbounded();
        let slot = Arc::new(Slot {
            frame: Mutex::new(None),
            signalled: AtomicBool::new(false),
            offset: Mutex::new(None),
        });
        let for_thread = Arc::clone(&slot);
        let thread_name = name.to_owned();
        let history = stream.history;
        std::thread::Builder::new()
            .name(format!("term-vt {name}"))
            .spawn(move || {
                let thread = Thread {
                    name: thread_name,
                    typist,
                    engine: None,
                    snapshot: Vec::new(),
                    history,
                    offset: 0,
                    dirty: false,
                    seen: true,
                    last_publish: None,
                    hold_until: None,
                    colors,
                    option_as_alt: OptionAsAlt::default(),
                    updates,
                    slot: for_thread,
                };
                thread.run(stream, &received);
            })?;
        Ok(Vt { commands, slot })
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// The newest frame, when one was published since the last call.
    pub fn take_frame(&self) -> Option<Arc<Frame>> {
        self.slot.signalled.store(false, Ordering::Release);
        self.slot.frame.lock().take()
    }

    /// Where in the terminal's output the engine is, to attach again from: `None` before
    /// the first snapshot or output came.
    pub fn offset(&self) -> Option<u64> {
        *self.slot.offset.lock()
    }
}

struct Thread {
    /// The terminal's name, which its log lines say.
    name: String,
    typist: Typist,
    /// `None` until the first snapshot arrives.
    engine: Option<Engine>,
    snapshot: Vec<u8>,
    /// The history an engine made afresh keeps (`history`).
    history: usize,
    /// The next offset of the terminal's output the engine hasn't seen.
    offset: u64,
    /// What the frame shows changed since the last one went out: the program's output, or the
    /// view moving the screen or its selection.
    dirty: bool,
    seen: bool,
    last_publish: Option<Instant>,
    /// Synchronized output holds frames back until then.
    hold_until: Option<Instant>,
    colors: Colors,
    option_as_alt: OptionAsAlt,
    updates: UnboundedSender<Update>,
    slot: Arc<Slot>,
}

impl Thread {
    fn run(mut self, mut feed: Feed, commands: &Receiver<Command>) {
        loop {
            let deadline = self.next_frame_at();
            let timer = deadline.map_or_else(never, crossbeam_channel::at);
            select! {
                recv(feed.frames) -> frame => match frame {
                    Ok(frame) => self.stream(Stream::Frame(frame)),
                    Err(_) => self.ended(&mut feed),
                },
                recv(feed.events) -> said => match said {
                    Ok(Stream::Disconnected) => self.ended(&mut feed),
                    Ok(said) => self.stream(said),
                    Err(_) => feed.events = never(),
                },
                recv(commands) -> command => match command {
                    Ok(Command::Reattach { typist, stream, size }) => {
                        log::debug!("{}: attached again", self.name);
                        self.typist = typist;
                        feed = stream;
                        self.resize_engine(size);
                    }
                    Ok(command) => self.command(command),
                    Err(_) => return,
                },
                recv(timer) -> _ => {}
            }
            if self.next_frame_at().is_some_and(|at| at <= Instant::now()) {
                self.publish();
            }
        }
    }

    /// The view's stream, or the session, ended: the view is told, once, and nothing more is
    /// read of `feed` until the terminal is attached again.
    fn ended(&mut self, feed: &mut Feed) {
        feed.frames = never();
        feed.events = never();
        self.stream(Stream::Disconnected);
    }

    /// When the next frame should go out, if one is due.
    fn next_frame_at(&self) -> Option<Instant> {
        if !self.dirty || !self.seen || self.engine.is_none() {
            return None;
        }
        let paced = self
            .last_publish
            .map_or_else(Instant::now, |last| last + FRAME_INTERVAL);
        Some(self.hold_until.map_or(paced, |hold| hold.max(paced)))
    }

    fn publish(&mut self) {
        let Some(engine) = &mut self.engine else {
            return;
        };
        match engine.frame() {
            Ok(frame) => {
                log::trace!("{}: a frame of {} rows", self.name, frame.rows.len());
                *self.slot.frame.lock() = Some(Arc::new(frame));
                if !self.slot.signalled.swap(true, Ordering::AcqRel) {
                    let _ = self.updates.unbounded_send(Update::Frame);
                }
            }
            Err(error) => log::warn!("couldn't read a frame: {error}"),
        }
        self.dirty = false;
        self.last_publish = Some(Instant::now());
    }

    fn effects(&mut self) {
        let Some(engine) = &mut self.engine else {
            return;
        };
        for effect in engine.take_effects() {
            match effect {
                Effect::RenderHold(true) => {
                    self.hold_until = Some(Instant::now() + RENDER_HOLD_LIMIT);
                }
                Effect::RenderHold(false) => self.hold_until = None,
                Effect::Bell
                | Effect::WriteBack(_)
                | Effect::Title(_)
                | Effect::Pwd(_)
                | Effect::Clipboard(_)
                | Effect::Notification { .. }
                | Effect::Progress(_) => {}
            }
        }
    }

    fn apply_colors(&mut self) {
        if let Some(engine) = &mut self.engine
            && let Err(error) = engine.set_default_colors(self.colors.foreground, self.colors.background)
        {
            log::warn!("couldn't set the terminal's colours: {error}");
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Colors(colors) => {
                self.colors = colors;
                self.apply_colors();
                self.dirty = true;
            }
            Command::OptionAsAlt(option) => self.option_as_alt = option,
            Command::Seen(seen) => self.seen = seen,
            Command::Paste(text) => {
                if let Some(engine) = &mut self.engine {
                    match to_bottom(engine) {
                        Ok(moved) => self.dirty |= moved,
                        Err(error) => log::warn!("couldn't clear the selection: {error}"),
                    }
                }
                if let Err(error) = self.typist.paste(&text) {
                    log::warn!("couldn't paste: {error}");
                }
            }
            Command::Resize(size) => {
                if let Err(error) = self.typist.resize(size) {
                    log::warn!("couldn't resize the terminal: {error}");
                }
            }
            Command::Lead => {
                if let Err(error) = self.typist.lead() {
                    log::warn!("couldn't take terminal lead: {error}");
                }
            }
            Command::Copy(reply) => {
                let text = self
                    .engine
                    .as_ref()
                    .and_then(|engine| engine.selection_text().ok().flatten());
                let _ = reply.send(text);
            }
            other => {
                let Some(engine) = &mut self.engine else {
                    return;
                };
                let Driven { bytes, moved } = match drive(engine, other, self.option_as_alt) {
                    Ok(driven) => driven,
                    Err(error) => {
                        log::warn!("couldn't encode input: {error}");
                        Driven::default()
                    }
                };
                self.dirty |= moved;
                if !bytes.is_empty()
                    && let Err(error) = self.typist.input(&bytes)
                {
                    log::warn!("couldn't send input: {error}");
                }
            }
        }
    }
}

/// What a view command did: the bytes it sends the program, and whether it moved the screen or
/// its selection, which only a new frame shows.
#[derive(Default)]
struct Driven {
    bytes: Vec<u8>,
    moved: bool,
}

impl Driven {
    fn sent(bytes: Vec<u8>) -> Driven {
        Driven {
            bytes,
            moved: false,
        }
    }

    fn moved(moved: bool) -> Driven {
        Driven {
            bytes: Vec::new(),
            moved,
        }
    }
}

/// Applies a view command to the engine.
fn drive(
    engine: &mut Engine,
    command: Command,
    option_as_alt: OptionAsAlt,
) -> koyo_term_engine::Result<Driven> {
    Ok(match command {
        Command::Key(key) => {
            let bytes = engine.encode_key(&key.as_input(), option_as_alt)?;
            let typed = !bytes.is_empty() && key.action != KeyAction::Release;
            let moved = typed && to_bottom(engine)?;
            Driven { bytes, moved }
        }
        Command::Text(text) => Driven {
            moved: to_bottom(engine)?,
            bytes: text.into_bytes(),
        },
        Command::Mouse(input, geometry) => Driven::sent(engine.encode_mouse(&input, geometry)?),
        Command::Wheel { rows, at, geometry } => wheel(engine, rows, at, geometry)?,
        Command::Scroll(by) => Driven::moved(scrolled(engine, by)),
        Command::Select {
            anchor,
            head,
            unit,
            rectangle,
        } => {
            engine.select(anchor, head, unit, rectangle)?;
            Driven::moved(true)
        }
        Command::ClearSelection => {
            let selected = engine.has_selection();
            engine.clear_selection()?;
            Driven::moved(selected)
        }
        Command::Focus(focused) => Driven::sent(engine.encode_focus(focused)?),
        Command::Colors(_)
        | Command::OptionAsAlt(_)
        | Command::Seen(_)
        | Command::Copy(_)
        | Command::Paste(_)
        | Command::Resize(_)
        | Command::Lead
        | Command::Reattach { .. } => Driven::default(),
    })
}

/// Scrolls the screen `by`: whether it moved, as it doesn't past either end.
fn scrolled(engine: &mut Engine, by: Scroll) -> bool {
    let was = engine.scrollbar();
    engine.scroll(by);
    engine.scrollbar() != was
}

/// Back to the bottom of the screen with nothing selected, as a key, text or a paste goes there:
/// whether the screen moved or a selection went, which only a new frame shows. At the bottom
/// with nothing selected, as most typing is, nothing changes, so the program's echo goes out as
/// soon as it comes rather than a refresh after a frame of nothing new.
fn to_bottom(engine: &mut Engine) -> koyo_term_engine::Result<bool> {
    let moved = scrolled(engine, Scroll::Bottom);
    let selected = engine.has_selection();
    if selected {
        engine.clear_selection()?;
    }
    Ok(moved || selected)
}

/// The wheel: reported to a program that tracks the mouse, arrow keys to a full-screen one
/// that doesn't, and otherwise a scroll through the history.
fn wheel(
    engine: &mut Engine,
    rows: i32,
    at: MouseInput,
    geometry: Geometry,
) -> koyo_term_engine::Result<Driven> {
    use koyo_term_engine::{MouseAction, MouseButton};
    if rows == 0 {
        return Ok(Driven::default());
    }
    if engine.is_mouse_tracking() {
        let button = if rows < 0 {
            MouseButton::WheelUp
        } else {
            MouseButton::WheelDown
        };
        let mut out = Vec::new();
        for _ in 0..rows.unsigned_abs().min(10) {
            let press = MouseInput {
                action: MouseAction::Press,
                button: Some(button),
                ..at
            };
            out.extend(engine.encode_mouse(&press, geometry)?);
        }
        return Ok(Driven::sent(out));
    }
    if engine.wheel_sends_arrows() {
        let arrow: &[u8] = match (rows < 0, engine.application_cursor_keys()) {
            (true, true) => b"\x1bOA",
            (true, false) => b"\x1b[A",
            (false, true) => b"\x1bOB",
            (false, false) => b"\x1b[B",
        };
        return Ok(Driven::sent(
            arrow.repeat(rows.unsigned_abs().min(30) as usize),
        ));
    }
    Ok(Driven::moved(scrolled(engine, Scroll::Rows(rows))))
}

mod stream;
#[cfg(test)]
mod tests;
