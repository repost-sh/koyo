//! Lines of bytes, one message a line, as the links that carry JSON lines frame them (the app's
//! control socket, the workspace service): a line at most a limit long, its newline, and a
//! carriage return before it, not part of it. A frame of those links is one JSON value a line
//! ([`read_frame`], [`write_frame`]).

use std::fmt;
use std::io::{self, BufRead, Read, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// A failure to read or write a line.
#[derive(Debug)]
pub enum LineError {
    /// The connection failed, or ended in the middle of a line.
    Io(io::Error),
    /// The line is longer than the limit.
    TooLarge(usize),
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LineError::Io(error) => write!(f, "{error}"),
            LineError::TooLarge(limit) => write!(f, "a line longer than {limit} bytes"),
        }
    }
}

impl std::error::Error for LineError {}

impl From<io::Error> for LineError {
    fn from(error: io::Error) -> LineError {
        LineError::Io(error)
    }
}

/// Reads one line of at most `limit` bytes, without its newline; `None` at a clean end of the
/// stream. What it reads grows by what arrives, never past `limit` and its newline.
///
/// # Errors
/// [`LineError::TooLarge`] past `limit`; [`LineError::Io`] on a failure or a stream that ends
/// inside a line.
pub fn read_line<R: BufRead>(reader: &mut R, limit: usize) -> Result<Option<Vec<u8>>, LineError> {
    let mut line = Vec::new();
    let cap = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(2);
    let read = Read::take(&mut *reader, cap).read_until(b'\n', &mut line)?;
    if read == 0 {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') {
        if line.len() > limit {
            return Err(LineError::TooLarge(limit));
        }
        return Err(LineError::Io(io::ErrorKind::UnexpectedEof.into()));
    }
    line.pop();
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    if line.len() > limit {
        return Err(LineError::TooLarge(limit));
    }
    Ok(Some(line))
}

/// Writes `line` and its newline in one write, refusing one longer than `limit`.
///
/// # Errors
/// [`LineError::TooLarge`] past `limit`; [`LineError::Io`] on a failure.
pub fn write_line<W: Write>(
    writer: &mut W,
    mut line: Vec<u8>,
    limit: usize,
) -> Result<(), LineError> {
    if line.len() > limit {
        return Err(LineError::TooLarge(limit));
    }
    line.push(b'\n');
    writer.write_all(&line)?;
    writer.flush()?;
    Ok(())
}

/// A failure to read or write a frame.
#[derive(Debug)]
pub enum FrameError {
    /// The connection failed, or closed in the middle of a frame.
    Io(io::Error),
    /// The frame is longer than the limit.
    TooLarge(usize),
    /// The frame isn't valid JSON of its kind.
    Malformed(String),
}

impl From<io::Error> for FrameError {
    fn from(error: io::Error) -> FrameError {
        FrameError::Io(error)
    }
}

impl From<LineError> for FrameError {
    fn from(error: LineError) -> FrameError {
        match error {
            LineError::Io(error) => FrameError::Io(error),
            LineError::TooLarge(limit) => FrameError::TooLarge(limit),
        }
    }
}

/// Reads and parses one frame, a line of at most `limit` bytes; `None` at a clean end of the
/// stream.
///
/// # Errors
/// As [`read_line`], or [`FrameError::Malformed`].
pub fn read_frame<R: BufRead, T: DeserializeOwned>(
    reader: &mut R,
    limit: usize,
) -> Result<Option<T>, FrameError> {
    read_line(reader, limit)?
        .map(|line| {
            serde_json::from_slice(&line).map_err(|error| FrameError::Malformed(error.to_string()))
        })
        .transpose()
}

/// Writes one frame and its newline, refusing one longer than `limit`.
///
/// # Errors
/// [`FrameError::TooLarge`] past `limit`; [`FrameError::Io`] on a failure.
pub fn write_frame<W: Write, T: Serialize>(
    writer: &mut W,
    frame: &T,
    limit: usize,
) -> Result<(), FrameError> {
    let line =
        serde_json::to_vec(frame).map_err(|error| FrameError::Malformed(error.to_string()))?;
    Ok(write_line(writer, line, limit)?)
}
