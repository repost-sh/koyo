//! The waits on a terminal (`Wait`), looked at by its own thread as what they wait for changes:
//! its status and its control as they're set, its screen a moment after output came, and each
//! wait's time as it runs out. Right after input, a wait for the prompt or quiet first sees the
//! input taken: the program running, a command logged past where the log ended before it, or a
//! moment gone by. A wait the terminal closes under is answered from what it left, and one asked
//! of a terminal that no longer changes, closed a moment before or its program gone with a daemon
//! before, at once from what it has.

use std::time::{Duration, Instant};

use koyo_term_control::catalog::args::WaitFor;
use koyo_term_control::{
    ErrorCode, LogKind, ProtocolError, ScreenMatch, Status, TerminalRecord, WaitRequest, Waited,
};
use regex::Regex;

use super::Session;
use crate::request::Reply;

/// How long after input a wait for the prompt or quiet trusts a status that hasn't moved yet.
const SETTLE: Duration = Duration::from_secs(2);
/// How soon after output the screen is looked at again for the waits on it: once for a burst.
const LOOK: Duration = Duration::from_millis(50);

/// What a wait looks for, of a terminal's record and its screen.
struct Wanted {
    until: WaitFor,
    pattern: Option<Regex>,
    stable: Duration,
}

impl Wanted {
    /// What `wait` asks for; refused when its pattern isn't one, or it needs one and has none.
    fn of(wait: &WaitRequest) -> Result<Wanted, ProtocolError> {
        let invalid = |message: String| ProtocolError::new(ErrorCode::InvalidArgument, message);
        let pattern = match (wait.until, &wait.pattern) {
            (WaitFor::Text | WaitFor::Gone, Some(pattern)) => Some(
                Regex::new(pattern).map_err(|error| invalid(format!("pattern: {error}")))?,
            ),
            (WaitFor::Text | WaitFor::Gone, None) => {
                return Err(invalid("waiting for text or for it to go needs a pattern".into()));
            }
            _ => None,
        };
        Ok(Wanted {
            until: wait.until,
            pattern,
            stable: wait.stable,
        })
    }

    /// Whether it looks at the screen.
    fn on_screen(&self) -> bool {
        matches!(self.until, WaitFor::Text | WaitFor::Gone | WaitFor::Stable)
    }

    /// Whether `record` is as it waits for, `settled` whether the input it follows was taken;
    /// `None` for what the screen says.
    fn met_by(&self, record: &TerminalRecord, settled: bool) -> Option<bool> {
        let status = record.status;
        Some(match self.until {
            WaitFor::Quiet => settled && status.idle(),
            WaitFor::Prompt => settled && status == Status::Prompt,
            WaitFor::Running => status == Status::Running,
            WaitFor::Exited => status == Status::Exited,
            WaitFor::NeedsInput => status == Status::NeedsInput,
            WaitFor::Text | WaitFor::Gone | WaitFor::Stable => return None,
        })
    }

    /// Where its pattern first matches `lines`.
    fn found(&self, lines: &[String]) -> Option<ScreenMatch> {
        let pattern = self.pattern.as_ref()?;
        (lines.iter().enumerate()).find_map(|(row, line)| {
            let found = pattern.find(line)?;
            Some(ScreenMatch {
                row,
                col: line[..found.start()].chars().count(),
                text: found.as_str().to_owned(),
            })
        })
    }

    /// Whether a terminal that no longer changes, as `record` and its screen `lines` have it, is
    /// as it waits for: its screen holds still, and a pattern is gone only from a screen there
    /// is.
    fn met_now(
        &self,
        record: &TerminalRecord,
        lines: Option<&[String]>,
    ) -> (bool, Option<ScreenMatch>) {
        if let Some(met) = self.met_by(record, true) {
            return (met, None);
        }
        let found = lines.and_then(|lines| self.found(lines));
        match self.until {
            WaitFor::Text => (found.is_some(), found),
            WaitFor::Gone => (lines.is_some() && found.is_none(), None),
            _ => (true, None),
        }
    }
}

/// A wait under way: where it's answered, and what it looks at till then.
struct Waiting {
    reply: Reply<Waited>,
    looking: Looking,
}

/// What a wait looks for, and what it has seen since it began.
struct Looking {
    wanted: Wanted,
    started: Instant,
    ends: Instant,
    saw_running: bool,
    /// The commands log's end before the input it follows, until that input is seen taken.
    after_input: Option<u64>,
    /// The screen as last seen, and since when it's been so, for `Stable`.
    still: Option<(Vec<String>, Instant)>,
}

impl Looking {
    /// Whether the input it follows was taken by `now`, or it follows none.
    fn settled(&self, now: Instant) -> bool {
        self.after_input.is_none() || self.saw_running || now >= self.started + SETTLE
    }

    /// When it next has something to look at of its own accord: its time running out, the input
    /// it follows trusted taken, the screen held still long enough.
    fn due(&self) -> Instant {
        let settles = self.after_input.map(|_| self.started + SETTLE);
        let still = (self.still.as_ref()).map(|(_, since)| *since + self.wanted.stable);
        [settles, still].into_iter().flatten().fold(self.ends, Instant::min)
    }

    /// Whether it ends at `now`, met, with where its pattern was found, or out of time; `None`
    /// while it waits on. `lines` is the screen, when it was looked at now.
    fn judge(
        &mut self,
        record: &TerminalRecord,
        lines: Option<&[String]>,
        now: Instant,
    ) -> Option<(bool, Option<ScreenMatch>)> {
        let settled = self.settled(now);
        if settled {
            self.after_input = None;
        }
        let (met, found) = match self.wanted.met_by(record, settled) {
            Some(met) => (met, None),
            None => self.on_screen(lines, now),
        };
        (met || now >= self.ends).then_some((met, found))
    }

    /// Whether the screen is as it waits for at `now`, as last looked at, `lines` when it was
    /// looked at now: unlooked at, it's as it was, which didn't end the wait.
    fn on_screen(&mut self, lines: Option<&[String]>, now: Instant) -> (bool, Option<ScreenMatch>) {
        if self.wanted.until == WaitFor::Stable {
            if let Some(rows) = lines {
                let held = (self.still.as_ref()).is_some_and(|(seen, _)| seen.as_slice() == rows);
                if !held {
                    self.still = Some((rows.to_vec(), now));
                }
            }
            let still = (self.still.as_ref()).is_some_and(|(_, since)| now >= *since + self.wanted.stable);
            return (still, None);
        }
        let Some(lines) = lines else {
            return (false, None);
        };
        let found = self.wanted.found(lines);
        match self.wanted.until {
            WaitFor::Gone => (found.is_none(), None),
            _ => (found.is_some(), found),
        }
    }
}

impl Waiting {
    /// Answers it, met or not, the terminal as `record` has it.
    fn answer(self, record: &TerminalRecord, (met, found): (bool, Option<ScreenMatch>), closed_ms: Option<u64>) {
        self.reply.ok(Waited {
            met,
            elapsed_ms: u64::try_from(self.looking.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            record: record.clone(),
            closed_ms,
            found,
            saw_running: self.looking.saw_running,
        });
    }
}

/// The waits on a terminal.
#[derive(Default)]
pub struct Waits {
    waiting: Vec<Waiting>,
    /// When the screen is looked at again for the waits on it: a moment after output came.
    look: Option<Instant>,
}

impl Waits {
    /// Output came at `now`: the screen is looked at again a moment on, for the waits on it.
    pub fn output(&mut self, now: Instant) {
        if self.waiting.iter().any(|waiting| waiting.looking.wanted.on_screen()) {
            self.look.get_or_insert(now + LOOK);
        }
    }

    /// The program's status became `status`, which a wait sees even when it's gone by its look.
    pub fn status(&mut self, status: Status) {
        if status == Status::Running {
            for waiting in &mut self.waiting {
                waiting.looking.saw_running = true;
            }
        }
    }

    /// A command was logged, the commands log now ending at `end`: the input a wait follows,
    /// before it, was taken.
    pub fn logged(&mut self, end: u64) {
        for Waiting { looking, .. } in &mut self.waiting {
            looking.after_input = looking.after_input.filter(|before| end <= *before);
        }
    }

    /// When a wait next has something to look at of its own accord.
    pub fn due(&self) -> Option<Instant> {
        self.waiting.iter().map(|waiting| waiting.looking.due()).chain(self.look).min()
    }

    /// Answers every wait from the terminal closed as `record` and its last screen `lines` have
    /// it, at `closed_ms`.
    pub fn closed(&mut self, record: &TerminalRecord, lines: Option<&[String]>, closed_ms: u64) {
        for waiting in self.waiting.drain(..) {
            let judged = waiting.looking.wanted.met_now(record, lines);
            waiting.answer(record, judged, Some(closed_ms));
        }
        self.look = None;
    }
}

/// How `wait` ends at once for a terminal that no longer changes, as `record` and its screen
/// `lines` have it, closed at `closed_ms` when it was: closed a moment before, or its program gone
/// with a daemon before.
pub fn at_once(
    wait: &WaitRequest,
    record: &TerminalRecord,
    lines: Option<&[String]>,
    closed_ms: Option<u64>,
) -> Result<Waited, ProtocolError> {
    let (met, found) = Wanted::of(wait)?.met_now(record, lines);
    Ok(Waited {
        met,
        elapsed_ms: 0,
        record: record.clone(),
        closed_ms,
        found,
        saw_running: false,
    })
}

impl Session {
    /// Waits as `wait` asks, answering `reply` once the terminal is so, or its time ran out.
    pub(super) fn wait(&mut self, reply: Reply<Waited>, wait: &WaitRequest) {
        let wanted = match Wanted::of(wait) {
            Ok(wanted) => wanted,
            Err(error) => return reply.err(error),
        };
        let now = Instant::now();
        let logged = self.journal.end(LogKind::Commands);
        if wanted.on_screen() {
            self.waits.look = Some(now);
        }
        let looking = Looking {
            wanted,
            started: now,
            ends: now + wait.timeout,
            saw_running: self.record.status == Status::Running,
            after_input: wait.after_input.filter(|before| logged <= *before),
            still: None,
        };
        self.waits.waiting.push(Waiting { reply, looking });
        self.check_waits();
    }

    /// Answers the waits on the terminal that are met now, or out of time: the screen is looked
    /// at when it's due to be. One whose caller gave up on it is let go.
    pub(super) fn check_waits(&mut self) {
        self.waits.waiting.retain(|waiting| waiting.reply.is_awaited());
        if self.waits.waiting.is_empty() {
            self.waits.look = None;
            return;
        }
        let now = Instant::now();
        let lines = if self.waits.look.is_some_and(|look| look <= now) {
            self.waits.look = None;
            self.screen_lines()
        } else {
            None
        };
        let mut waiting_on = Vec::new();
        for mut waiting in std::mem::take(&mut self.waits.waiting) {
            match waiting.looking.judge(&self.record, lines.as_deref(), now) {
                Some(judged) => waiting.answer(&self.record, judged, None),
                None => waiting_on.push(waiting),
            }
        }
        self.waits.waiting = waiting_on;
    }

    /// The screen's lines, as `ReadScreen` reads them.
    pub(super) fn screen_lines(&mut self) -> Option<Vec<String>> {
        match super::send::screen_read(&mut self.engine, &self.record) {
            Ok(screen) => Some(screen.lines),
            Err(error) => {
                log::warn!("{}: couldn't read the screen for a wait: {error}", self.record.handle);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wait's request, for `until`.
    fn wait_for(until: WaitFor) -> WaitRequest {
        WaitRequest {
            handle: koyo_term_control::Handle("term_x".into()),
            until,
            pattern: Some("done".into()),
            stable: Duration::ZERO,
            timeout: Duration::ZERO,
            after_input: None,
        }
    }

    #[test]
    fn a_wait_whose_input_is_trusted_taken_sleeps_until_its_time_runs_out() {
        let started = Instant::now();
        let ends = started + Duration::from_mins(1);
        let mut looking = Looking {
            wanted: Wanted::of(&wait_for(WaitFor::Prompt)).unwrap(),
            started,
            ends,
            saw_running: true,
            after_input: Some(0),
            still: None,
        };
        let mut record = crate::registry::tests::record("main", "/w/main");
        record.status = Status::Running;
        assert!(looking.judge(&record, None, started).is_none());
        assert_eq!(looking.due(), ends, "nothing of its own to look at till then");
    }

    #[test]
    fn a_match_says_where_on_the_screen_it_is() {
        let lines = ["one".to_owned(), "été done".to_owned()];
        let found = Wanted::of(&wait_for(WaitFor::Text)).unwrap().found(&lines).unwrap();
        assert_eq!((found.row, found.col, found.text.as_str()), (1, 4, "done"));
    }
}
