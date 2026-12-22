//! A terminal's last screen and scrollback, kept on disk with the offset in the program's output
//! it shows the screen at: written once the screen changed and 30 s went by, when the program
//! exits and when the daemon stops. A daemon started next takes a running program back from its
//! holder at that offset (`taken`); a terminal whose program is gone reads as it was, and one run
//! again starts from it. Only the engine that wrote a file reads it; another's is removed.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use koyo_term_control::{ErrorCode, ProtocolError, TerminalRecord};
use koyo_term_engine::{Engine, GHOSTTY_COMMIT, Size};

use super::Session;

/// How long a changed screen waits to be written.
const EVERY: Duration = Duration::from_secs(30);

/// What a restored screen is followed by: the modes of the program that drew it reset, its
/// text kept, and a line saying what happened.
const RESTORED: &[u8] = b"\x1b[?1049l\x1b[!p\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\
\x1b[?2004l\r\n\x1b[2m[restored after the terminal daemon restarted]\x1b[0m\r\n";

pub fn path(terminal_dir: &Path) -> PathBuf {
    terminal_dir.join("snapshot.bin")
}

/// Whether the screen changed since it was last written, and when that was.
pub(super) struct Kept {
    pub(super) changed: bool,
    at: Instant,
}

impl Default for Kept {
    fn default() -> Kept {
        Kept {
            changed: false,
            at: Instant::now(),
        }
    }
}

impl Kept {
    /// When the screen is next written, while it has changed since it last was.
    pub(super) fn due(&self) -> Option<Instant> {
        self.changed.then_some(self.at + EVERY)
    }
}

impl Session {
    /// Writes the screen when it changed and its time came.
    pub(super) fn keep_if_due(&mut self) {
        if self.kept.due().is_some_and(|due| due <= Instant::now()) {
            self.keep();
        }
    }

    /// Writes the screen now, at the output's offset now.
    pub(super) fn keep(&mut self) {
        let path = path(&self.daemon.dir.terminal(&self.record.handle));
        if let Err(error) = save(&path, &self.engine, self.ring.end()) {
            log::warn!("{}: couldn't keep the screen: {error}", self.record.handle);
        }
        self.kept = Kept::default();
    }
}

/// The format line, the offset, then the engine's snapshot; the file is whole or absent.
fn save(path: &Path, engine: &Engine, offset: u64) -> io::Result<()> {
    let mut bytes = header();
    bytes.extend(offset.to_be_bytes());
    bytes.extend(engine.snapshot().map_err(io::Error::other)?);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("bin.partial");
    std::fs::write(&partial, &bytes)?;
    std::fs::rename(&partial, path)
}

/// The engine the file holds, and the offset it shows the screen at, when this build's engine
/// wrote it.
pub fn load(path: &Path) -> Option<(Engine, u64)> {
    let bytes = std::fs::read(path).ok()?;
    let restored = (bytes.strip_prefix(header().as_slice()))
        .and_then(|rest| rest.split_first_chunk::<8>())
        .ok_or_else(|| "another engine wrote it".to_owned())
        .and_then(|(offset, snapshot)| {
            let engine = Engine::restore(snapshot).map_err(|error| error.to_string())?;
            Ok((engine, u64::from_be_bytes(*offset)))
        });
    match restored {
        Ok(restored) => Some(restored),
        Err(error) => {
            log::info!("discarding {}: {error}", path.display());
            let _ = std::fs::remove_file(path);
            None
        }
    }
}

/// The engine a session starts with: the kept screen when there is one, sized to `size`,
/// the modes of the program that drew it reset; else a fresh one.
pub(super) fn engine(
    terminal_dir: &Path,
    size: Size,
    scrollback: usize,
) -> Result<Engine, ProtocolError> {
    let fresh = |error: String| {
        ProtocolError::new(
            ErrorCode::Internal,
            format!("couldn't make a terminal engine: {error}"),
        )
    };
    let Some((mut engine, _)) = load(&path(terminal_dir)) else {
        return Engine::new(size, scrollback).map_err(|error| fresh(error.to_string()));
    };
    engine
        .resize(size)
        .map_err(|error| fresh(error.to_string()))?;
    engine.write(RESTORED);
    Ok(engine)
}

/// The kept screen of a terminal with no session, as `ReadScreen` answers, and the offset in
/// its program's output it shows the screen at.
pub fn screen(
    terminal_dir: &Path,
    record: &TerminalRecord,
) -> Option<(koyo_term_control::ScreenRead, u64)> {
    let (mut engine, offset) = load(&path(terminal_dir))?;
    let screen = super::send::screen_read(&mut engine, record).ok()?;
    Some((screen, offset))
}

fn header() -> Vec<u8> {
    format!("koyo-snapshot 2 ghostty {GHOSTTY_COMMIT}\n").into_bytes()
}
