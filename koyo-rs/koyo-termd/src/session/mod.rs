//! One terminal, on its own thread: the thread owns the PTY, the child, the headless engine
//! (which can't leave it), the byte ring and the views attached, and acts on commands from the
//! sessions.

mod activity;
mod cmd;
mod commands;
mod contained;
mod control;
mod due;
mod effects;
mod environment;
mod handoff;
mod held;
mod input;
pub mod integration;
mod keys;
mod lead;
mod persist;
mod pin;
mod pty;
mod remains;
mod ring;
mod send;
mod spawning;
mod status;
mod stream;
mod taken;
mod waits;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use crossbeam_channel::{Receiver, Sender, after, at, never};
use koyo_term_control::{
    Actor, CloseAfterExit, EventKind, Exit, Size, Status, TerminalRecord,
    Theme, now_ms,
};
use koyo_term_engine::{Engine, PromptScanner};
use parking_lot::Mutex;

use crate::holder::manager::Link;
use crate::journal::Journal;
use crate::server::Daemon;
pub use cmd::{Attached, Cmd, Programs};
pub use control::LEASE_MS;
use handoff::{Handoff, LOOK_AGAIN};
pub use persist::screen as kept_screen;
pub use pin::sized;
pub use remains::Remains;
pub use spawning::{launch, start};
pub use taken::take_back_all;
pub use waits::at_once as waited_at_once;

pub(crate) use pty::{Command, Pty, open as open_pty, read_spinning};
pub(crate) use ring::Ring;

/// How much raw output a terminal keeps for catch-up and stream reads.
pub(crate) const RING_BYTES: usize = 8 << 20;
/// How much history the engine keeps, in bytes of cells.
pub(crate) const SCROLLBACK_BYTES: usize = 10_000 * 256;
/// The most output taken in at once.
pub(super) const FRAME_BYTES: usize = 64 * 1024;

/// What the daemon keeps of a session: its handle, its command channel, and the live
/// record and preview the thread keeps up to date for lists.
pub struct SessionHandle {
    pub tx: Sender<Cmd>,
    pub live: Arc<Live>,
    pub thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

#[derive(Default)]
pub struct Live {
    pub record: Mutex<Option<TerminalRecord>>,
    pub preview: Mutex<String>,
    /// The theme the engine answers the program with, and which it's started again in: its
    /// opener's, then its lead's.
    pub theme: Mutex<Option<Theme>>,
}

pub struct Session {
    pub(super) daemon: Arc<Daemon>,
    pub(super) record: TerminalRecord,
    live: Arc<Live>,
    pub(super) engine: Engine,
    pub(super) ring: Ring,
    scanner: PromptScanner,
    status: status::Tracker,
    journal: Journal,
    commands: commands::Commands,
    typing: Option<activity::Typing>,
    pub(super) pty: Option<Link>,
    /// The views attached, by their lanes' ids.
    pub(super) views: HashMap<u64, Attached>,
    /// The session whose pin `record.pinned` is, which takes it with it when it goes.
    pub(super) pinned_by: Option<u32>,
    /// The program's output, from the PTY's reader, and what wakes the thread for it.
    handoff: Option<Arc<Handoff>>,
    woken: Receiver<()>,
    /// Output came at the last look: look again soon, rather than be woken for it.
    flowing: bool,
    exit_rx: Receiver<Exit>,
    /// Set by `Close`: the program was told to go, and is killed after the grace period.
    pub(super) closing: Option<Instant>,
    /// When the preview is read again, after output came: a moment on, once for a burst.
    preview_due: Option<Instant>,
    kept: persist::Kept,
    /// Who currently leads the terminal's size and theme (`lead.rs`).
    lead: lead::Lead,
    /// The waits on the terminal (`waits.rs`).
    waits: waits::Waits,
    /// The line typed into its login shell once it's at its prompt, until it's typed.
    typed: Option<String>,
    /// When the terminal is closed, its program ended as long ago as whoever opened it chose
    /// (`TerminalRecord::close_after_exit`), while it's ended.
    outlives: Option<Instant>,
    /// Whether the clients were told the terminal opened (`Session::opened`), its first event:
    /// what changes before goes into the record that event carries, unsaid.
    said_opened: bool,
}

/// What ends the session's loop.
pub enum Ended {
    /// The terminal was closed, and leaves what the daemon keeps of it a while.
    Closed(Box<Remains>),
    Shutdown,
    /// The daemon went down and left the program to its holder.
    Left,
    /// The thread panicked; the terminal is kept, marked as exited.
    Crashed,
}

impl Session {
    fn run(mut self, cmd_rx: &Receiver<Cmd>) {
        let ended = loop {
            let look = if self.flowing {
                after(LOOK_AGAIN)
            } else {
                never()
            };
            let due = self.next_due(Instant::now()).map_or_else(never, at);
            crossbeam_channel::select! {
                recv(self.woken) -> _ => self.take_output(),
                recv(look) -> _ => self.take_output(),
                recv(self.exit_rx) -> exit => {
                    self.exit_rx = never();
                    if let Ok(exit) = exit {
                        self.exited(exit);
                        if self.closing.is_some() {
                            break self.closed();
                        }
                    }
                }
                recv(cmd_rx) -> cmd => match cmd {
                    Ok(cmd) => if let Some(ended) = self.command(cmd) { break ended },
                    Err(_) => break Ended::Shutdown,
                },
                recv(due) -> _ => if let Some(ended) = self.tick() { break ended },
            }
            self.check_waits();
        };
        self.flush_typing();
        let closed = matches!(ended, Ended::Closed(_));
        let handle = self.record.handle.clone();
        self.daemon.session_ended(&handle, ended);
        if closed {
            for cmd in cmd_rx.try_iter() {
                self.daemon.without_session(&handle, cmd);
            }
        }
    }

    /// Raw bytes from the program: into the ring, the engine, and out to every view.
    pub(super) fn output(&mut self, chunk: &Bytes) {
        self.record.last_output_ms = now_ms();
        let start = self.ring.end();
        self.ring.append(chunk);
        let marks = self.write_marked(chunk, start);
        self.status.output(Instant::now(), &marks);
        self.waits.output(Instant::now());
        self.effects();
        self.follow_status();
        self.preview_due
            .get_or_insert_with(|| Instant::now() + due::SOON);
        self.kept.changed = true;
        self.fan_out(start, chunk);
    }

    /// Has the engine answer the program with `theme`, and tells a program that asked to hear
    /// of it that it turned light or dark.
    pub(super) fn set_theme(&mut self, theme: Theme) {
        *self.live.theme.lock() = Some(theme);
        let report = (self.engine)
            .set_colors(&theme.colors)
            .and_then(|()| self.engine.set_color_scheme(theme.dark));
        match report {
            Ok(Some(report)) => self.write_pty(&report),
            Ok(None) => {}
            Err(error) => log::warn!("{}: couldn't set the theme: {error}", self.record.handle),
        }
    }

    pub(super) fn write_pty(&mut self, bytes: &[u8]) {
        if let Some(handoff) = &self.handoff {
            handoff.expect_output();
        }
        if let Some(pty) = &self.pty
            && let Err(error) = pty.write(bytes)
        {
            log::warn!(
                "{}: couldn't write to the program: {error}",
                self.record.handle
            );
        }
    }

    fn exited(&mut self, exit: Exit) {
        self.take_output();
        if let Some(link) = self.pty.take() {
            link.release();
        }
        self.record.pid = None;
        self.record.exit = Some(exit);
        self.set_status(Status::Exited, &status::ended(exit));
        self.keep();
        self.tell(&EventKind::Exited { exit }, true);
        self.outlives = match self.record.close_after_exit {
            CloseAfterExit::Never => None,
            CloseAfterExit::After(after) => Some(Instant::now() + after),
        };
        let action = match (exit.code, exit.signal) {
            (Some(code), _) => format!("the program exited with {code}"),
            (None, Some(signal)) => format!("the program killed by signal {signal}"),
            (None, None) => "the program exited".to_owned(),
        };
        self.log(&Actor::system(), String::new(), action, Ok(()));
    }

    /// Does what's due of its own accord; how the session ends, when closing the terminal its
    /// program ended long enough ago was.
    fn tick(&mut self) -> Option<Ended> {
        if self.outlives.is_some_and(|at| at <= Instant::now())
            && self.pty.is_none()
            && self.closing.is_none()
        {
            log::info!("{}: closed, its program ended a while ago", self.record.handle);
            return Some(self.closed());
        }
        self.expire_lease();
        self.flush_idle_typing();
        if self.grace_ends().is_some_and(|over| over <= Instant::now())
            && let Some(pty) = &self.pty
        {
            let _ = pty.signal(libc::SIGKILL);
        }
        self.resume_lagging();
        self.keep_if_due();
        self.follow_status();
        if self.preview_due.is_some_and(|due| due <= Instant::now()) {
            self.preview_due = None;
            self.refresh_preview();
        }
        None
    }

    pub(super) fn hangup(&self) {
        if let Some(pty) = &self.pty {
            let _ = pty.signal(libc::SIGHUP);
        }
    }

    pub(super) fn set_status(&mut self, status: Status, reason: &str) {
        if self.record.status == status && self.record.status_reason == reason {
            return;
        }
        self.record.status = status;
        reason.clone_into(&mut self.record.status_reason);
        self.waits.status(status);
        let progress = self.record.progress;
        let reason = reason.to_owned();
        self.tell(
            &EventKind::Status {
                status,
                reason,
                progress,
            },
            false,
        );
    }

    /// The status as the tracker reads it now, while the program runs.
    fn follow_status(&mut self) {
        if self.pty.is_none() {
            return;
        }
        if self.record.last_exit != self.status.last_exit {
            self.record.last_exit = self.status.last_exit;
            self.publish(false);
        }
        if let Some((status, reason)) = self.status.status(Instant::now()) {
            self.set_status(status, &reason);
        }
        self.type_opened_line();
    }

    /// Tells every client `kind` of the terminal, as of a version past every event said before,
    /// which the record takes first, where lists read it (`durable` also hands it to the
    /// registry): a client that has the record as of then applies only what's said after.
    pub(super) fn tell(&mut self, kind: &EventKind, durable: bool) {
        self.record.version = self.daemon.next_version();
        self.publish(durable);
        if self.said_opened {
            self.daemon.broadcast(&self.record, kind);
        }
    }

    /// Tells every client the terminal opened, as it is now, its first event: what changed
    /// before, as its program started, is in it.
    pub(super) fn opened(&mut self) {
        self.record.version = self.daemon.next_version();
        self.publish(true);
        let terminal = Box::new(self.record.clone());
        self.daemon
            .broadcast(&self.record, &EventKind::Opened { terminal });
        self.said_opened = true;
    }

    /// Copies the record where lists read it; `durable` also hands it to the registry.
    pub(super) fn publish(&mut self, durable: bool) {
        self.record.attached_clients = self.clients_attached();
        *self.live.record.lock() = Some(self.record.clone());
        if durable {
            self.daemon.registry.lock().put(self.record.clone());
        }
    }

    fn refresh_preview(&mut self) {
        let text = match self.engine.screen_text(koyo_term_engine::TextFormat::Plain) {
            Ok(text) => text,
            Err(error) => {
                log::debug!(
                    "{}: couldn't read the screen for a preview: {error}",
                    self.record.handle
                );
                return;
            }
        };
        let last = text
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default();
        *self.live.preview.lock() = last.trim_end().chars().take(200).collect();
    }
}

pub fn engine_size(size: Size) -> koyo_term_engine::Size {
    koyo_term_engine::Size {
        cols: size.cols,
        rows: size.rows,
        cell_width_px: size.cell_width_px,
        cell_height_px: size.cell_height_px,
    }
}
