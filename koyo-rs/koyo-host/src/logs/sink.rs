//! Where kept records go: the terminal Koyo runs from, or a file that starts over once it
//! has grown, keeping what it held beside it.

use std::io::{self, IsTerminal as _, Write as _};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, FixedOffset, Local};
use koyo_daemon::logfile::LogFile;
use log::{Level, Record};

pub(super) enum Sink {
    /// Standard error, coloured when it's a terminal.
    Terminal {
        colour: bool,
    },
    File(Mutex<LogFile>),
}

impl Sink {
    pub(super) fn terminal() -> Self {
        Sink::Terminal {
            colour: io::stderr().is_terminal(),
        }
    }

    pub(super) fn write(&self, record: &Record<'_>) {
        let colour = matches!(self, Sink::Terminal { colour: true });
        let line = line(&Local::now().fixed_offset(), record, colour);
        let written = match self {
            Sink::Terminal { .. } => io::stderr().write_all(line.as_bytes()),
            Sink::File(file) => (file.lock().unwrap_or_else(PoisonError::into_inner)).write(&line),
        };
        if let Err(error) = written {
            let _ = writeln!(io::stderr(), "koyo: couldn't write the log: {error}");
        }
    }
}

/// `record` as a line of the log: when, how bad, where from, and what.
fn line(now: &DateTime<FixedOffset>, record: &Record<'_>, colour: bool) -> String {
    let level = record.level();
    let time = now.format("%Y-%m-%dT%H:%M:%S%:z");
    let (target, message) = (record.target(), record.args());
    if colour {
        let tint = match record.level() {
            Level::Error => "31",
            Level::Warn => "33",
            Level::Info => "32",
            Level::Debug => "34",
            Level::Trace => "35",
        };
        format!(
            "\x1b[2m{time}\x1b[0m \x1b[1;{tint}m{level:<5}\x1b[0m \x1b[2m[{target}]\x1b[0m {message}\n"
        )
    } else {
        format!("{time} {level:<5} [{target}] {message}\n")
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;

    use super::*;

    fn at_noon() -> DateTime<FixedOffset> {
        let offset = FixedOffset::east_opt(3600).unwrap();
        offset.with_ymd_and_hms(2026, 10, 28, 12, 0, 5).unwrap()
    }

    #[test]
    fn a_line_says_when_how_bad_where_from_and_what() {
        let warning = |colour| {
            let record = Record::builder()
                .level(Level::Warn)
                .target("koyo::settings")
                .args(format_args!("ignoring unreadable settings.json"))
                .build();
            line(&at_noon(), &record, colour)
        };
        assert_eq!(
            warning(false),
            "2026-10-28T12:00:05+01:00 WARN  [koyo::settings] ignoring unreadable settings.json\n"
        );
        let coloured = warning(true);
        assert!(coloured.contains("\x1b[1;33mWARN \x1b[0m"), "{coloured:?}");
    }
}
