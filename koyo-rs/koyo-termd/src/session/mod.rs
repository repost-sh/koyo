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
mod ring;
mod send;
mod spawning;
mod status;
mod stream;
mod taken;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use crossbeam_channel::{Receiver, Sender, after, at, never};
use koyo_term_control::{
    Actor, Controller, EventKind, Exit, Size, Status, TerminalRecord,
    Theme, now_ms,
};
use koyo_term_engine::{Engine, PromptScanner};
use parking_lot::Mutex;

use crate::journal::Journal;
use crate::server::Daemon;
pub use cmd::{Attached, Cmd, Programs};
use handoff::{Handoff, LOOK_AGAIN};
pub use persist::screen as kept_screen;
pub use pin::sized;
pub use spawning::{launch, start};
pub use taken::take_back_all;

pub(crate) use pty::{Command, Pty, open as open_pty, read_spinning};
pub(crate) use ring::Ring;

/// How much raw output a terminal keeps for catch-up and stream reads.
pub(crate) const RING_BYTES: usize = 8 << 20;
/// How much history the engine keeps, in bytes of cells.
pub(crate) const SCROLLBACK_BYTES: usize = 10_000 * 256;
/// The most output taken in at once.
pub(super) const FRAME_BYTES: usize = 64 * 1024;
/// After a close, how long the program gets to end on SIGHUP before SIGKILL.
pub(super) const CLOSE_GRACE: Duration = Duration::from_secs(5);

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
    /// Agents another agent took the terminal from, by actor id, and who took it: their
    /// writes say so until they claim again.
    taken: HashMap<String, Controller>,
    journal: Journal,
    commands: commands::Commands,
    typing: Option<activity::Typing>,
    pub(super) pty: Option<held::Link>,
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
}

/// What ends the session's loop.
pub enum Ended {
    Closed,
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
                            break Ended::Closed;
                        }
                    }
                }
                recv(cmd_rx) -> cmd => match cmd {
                    Ok(cmd) => if let Some(ended) = self.command(cmd) { break ended },
                    Err(_) => break Ended::Shutdown,
                },
                recv(due) -> _ => self.tick(),
            }
        };
        self.flush_typing();
        self.daemon.session_ended(&self.record.handle, &ended);
    }

    /// Raw bytes from the program: into the ring, the engine, and out to every view.
    pub(super) fn output(&mut self, chunk: &Bytes) {
        self.record.last_output_ms = now_ms();
        let start = self.ring.end();
        self.ring.append(chunk);
        let marks = self.write_marked(chunk, start);
        self.status.output(Instant::now(), &marks);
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
            .set_default_colors(theme.foreground.into(), theme.background.into())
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
        let reason = match (exit.code, exit.signal) {
            (Some(code), _) => format!("exited {code}"),
            (None, Some(signal)) => format!("killed by signal {signal}"),
            (None, None) => "exited".to_owned(),
        };
        self.set_status(Status::Exited, &reason);
        self.keep();
        self.publish(true);
        self.daemon
            .broadcast(&self.record, &EventKind::Exited { exit });
        let action = format!(
            "the program {}",
            reason.replacen("exited ", "exited with ", 1)
        );
        self.log(&Actor::system(), String::new(), action, Ok(()));
    }

    fn tick(&mut self) {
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
        self.publish(false);
        self.daemon.broadcast(
            &self.record,
            &EventKind::Status {
                status,
                reason: reason.to_owned(),
                progress: self.record.progress,
            },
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
