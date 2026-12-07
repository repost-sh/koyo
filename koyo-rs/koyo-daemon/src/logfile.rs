//! A daemon's log: one line a record to its log file, which starts over at a megabyte keeping
//! the one before beside it as `.log.old`; or to stderr when run in the foreground.
//! `KOYO_LOG`, else `RUST_LOG`, sets the level (`debug`, `trace`); the default is info.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use log::{Level, LevelFilter, Log, Metadata, Record};

/// How much a log holds before it starts over.
pub const LIMIT: u64 = 1 << 20;

/// Starts the log of the daemon `program` in `path`, or on stderr when `path` is `None`, and
/// sends panics to it. `program` names the daemon on stderr when the file can't be written.
pub fn init(path: Option<&Path>, program: &'static str) -> io::Result<()> {
    let level = std::env::var("KOYO_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|value| value.parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::Info);
    let sink = match path {
        Some(path) => Sink::File(Mutex::new(LogFile::open(path.to_owned(), LIMIT)?)),
        None => Sink::Stderr,
    };
    log::set_max_level(level);
    log::set_boxed_logger(Box::new(Logger {
        level,
        sink,
        program,
    }))
    .map_err(io::Error::other)?;
    std::panic::set_hook(Box::new(|panic| {
        let place = panic
            .location()
            .map_or_else(|| "an unknown place".to_owned(), ToString::to_string);
        let message = panic.payload_as_str().unwrap_or("no message");
        log::error!("panicked at {place}: {message}");
    }));
    Ok(())
}

enum Sink {
    Stderr,
    File(Mutex<LogFile>),
}

struct Logger {
    level: LevelFilter,
    sink: Sink,
    program: &'static str,
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= self.level
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = line(record);
        let written = match &self.sink {
            Sink::Stderr => io::stderr().write_all(line.as_bytes()),
            Sink::File(file) => file
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .write(&line),
        };
        if let Err(error) = written {
            let _ = writeln!(
                io::stderr(),
                "{}: couldn't write the log: {error}",
                self.program
            );
        }
    }

    fn flush(&self) {}
}

fn line(record: &Record<'_>) -> String {
    let time = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.3f%:z");
    let level: Level = record.level();
    format!(
        "{time} {level:<5} [{}] {}\n",
        record.target(),
        record.args()
    )
}

/// A log file and the one before it, `name.log` and `name.log.old`.
pub struct LogFile {
    path: PathBuf,
    file: File,
    /// How much it holds.
    size: u64,
    /// How much it holds before it starts over.
    limit: u64,
}

impl LogFile {
    /// Opens the log at `path` to add to it, starting over if it's past `limit` already.
    pub fn open(path: PathBuf, limit: u64) -> io::Result<LogFile> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        let mut log = LogFile {
            path,
            file,
            size,
            limit,
        };
        if log.size >= limit {
            log.start_over()?;
        }
        Ok(log)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Adds `line`, starting over once the log is past its limit.
    pub fn write(&mut self, line: &str) -> io::Result<()> {
        self.file.write_all(line.as_bytes())?;
        self.size += line.len() as u64;
        if self.size >= self.limit {
            self.start_over()?;
        }
        Ok(())
    }

    /// Moves what the log holds to the old log, replacing it, and starts an empty one.
    fn start_over(&mut self) -> io::Result<()> {
        let old = self.path.with_extension("log.old");
        let kept = fs::rename(&self.path, &old);
        self.file = File::create(&self.path)?;
        self.size = 0;
        kept
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::LogFile;
    use crate::service::fake::scratch;

    #[test]
    fn a_full_log_starts_over_keeping_the_one_before() {
        let dir = scratch("log-starts-over");
        let path = dir.join("Koyo.log");
        let mut log = LogFile::open(path.clone(), 20).unwrap();
        log.write("the first line\n").unwrap();
        log.write("the second line\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        let old = dir.join("Koyo.log.old");
        assert_eq!(
            fs::read_to_string(&old).unwrap(),
            "the first line\nthe second line\n"
        );
        log.write("the third\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "the third\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_log_already_full_starts_over_when_opened() {
        let dir = scratch("log-full-on-open");
        let path = dir.join("Koyo.log");
        fs::write(&path, "from the last run\n").unwrap();
        let log = LogFile::open(path.clone(), 10).unwrap();
        assert_eq!(log.size, 0);
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        assert_eq!(
            fs::read_to_string(dir.join("Koyo.log.old")).unwrap(),
            "from the last run\n"
        );
        drop(log);
        fs::write(&path, "short\n").unwrap();
        let log = LogFile::open(path, 1 << 20).unwrap();
        assert_eq!(log.size, 6);
        fs::remove_dir_all(dir).unwrap();
    }
}
