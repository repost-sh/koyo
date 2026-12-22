//! What a closed terminal leaves, which the daemon answers reads of it from for a while
//! (`server::closed`): the terminal as it ended, its last screen, and the newest of its output.
//! It's all in memory, and bounded, so what closed terminals leave can't pile up.

use std::path::Path;

use koyo_term_control::{Control, ScreenRead, Status, TerminalRecord, TerminalSummary, now_ms};

use super::{Ended, Ring, Session, persist, send};

/// The most lines of output a closed terminal leaves, and the most bytes of them: whichever
/// comes first, so a few long lines leave no more than many short ones.
const TAIL_LINES: usize = 1_000;
const TAIL_BYTES: usize = 256 * 1024;

/// What a closed terminal leaves.
pub struct Remains {
    /// When it was closed, in milliseconds since the epoch.
    pub closed_ms: u64,
    /// The terminal as a list showed it as it closed, its program ended as `exit` says.
    pub summary: TerminalSummary,
    /// Its last screen, when it had one.
    pub screen: Option<ScreenRead>,
    /// The newest of its output, at the offsets it had.
    pub tail: Ring,
}

impl Remains {
    /// What a terminal without a session leaves, its program gone with a daemon before this
    /// one: the screen it kept, and none of its output, the stream at the offset that screen
    /// shows it at.
    pub fn remembered(record: TerminalRecord, terminal_dir: &Path) -> Remains {
        let record = closed(record);
        let closed_ms = now_ms();
        let (screen, offset) = persist::screen(terminal_dir, &record)
            .map_or((None, 0), |(screen, offset)| (Some(screen), offset));
        Remains {
            closed_ms,
            summary: TerminalSummary {
                record,
                preview: String::new(),
            },
            screen: screen.map(|screen| ScreenRead {
                closed_ms: Some(closed_ms),
                ..screen
            }),
            tail: Ring::from(0, offset),
        }
    }
}

impl Session {
    /// How the session ends as its terminal is closed, with what the terminal leaves.
    pub(super) fn closed(&mut self) -> Ended {
        let record = closed(self.record.clone());
        let closed_ms = now_ms();
        let screen = match send::screen_read(&mut self.engine, &record) {
            Ok(screen) => Some(ScreenRead {
                closed_ms: Some(closed_ms),
                ..screen
            }),
            Err(error) => {
                log::warn!("{}: couldn't keep the last screen: {error}", record.handle);
                None
            }
        };
        let lines = screen.as_ref().map(|screen| screen.lines.as_slice());
        self.waits.closed(&record, lines, closed_ms);
        let summary = TerminalSummary {
            record,
            preview: self.live.preview.lock().clone(),
        };
        Ended::Closed(Box::new(Remains {
            closed_ms,
            summary,
            screen,
            tail: self.ring.tail(TAIL_LINES, TAIL_BYTES),
        }))
    }
}

/// `record` as a closed terminal's: no program, no one holding it, no one showing it.
fn closed(mut record: TerminalRecord) -> TerminalRecord {
    record.pid = None;
    record.status = Status::Exited;
    "closed".clone_into(&mut record.status_reason);
    record.control = Control::default();
    record.attached_clients = 0;
    record
}
