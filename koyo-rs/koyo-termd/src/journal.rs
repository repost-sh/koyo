//! A terminal's logs: appended to a line at a time, each file capped
//! and rotated once to `.1`, the older half dropped; and read on from an offset for a client,
//! which asks rather than reads the host's files (`ReadLog`).

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead as _, BufReader, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use koyo_term_control::{LogFrom, LogKind, LogRead};
use serde::Serialize;

/// How big a log grows before it's rotated.
pub const CAP_BYTES: u64 = 64 * 1024 * 1024;

pub struct Journal {
    dir: PathBuf,
    cap: u64,
}

impl Journal {
    /// The logs in the terminal folder `dir`, made with the first line.
    pub fn new(dir: PathBuf) -> Journal {
        Journal {
            dir,
            cap: CAP_BYTES,
        }
    }

    /// Appends `entry` as one line; where the log ends now, or `None` when it couldn't be
    /// written, which is logged and otherwise let go: a log never stops a terminal.
    pub fn append(&self, kind: LogKind, entry: &impl Serialize) -> Option<u64> {
        let mut line = match serde_json::to_vec(entry) {
            Ok(line) => line,
            Err(error) => {
                log::warn!("couldn't write a {kind:?} line: {error}");
                return None;
            }
        };
        line.push(b'\n');
        match self.write(kind, &line) {
            Ok(end) => Some(end),
            Err(error) => {
                log::warn!("couldn't append to {}: {error}", self.dir.display());
                None
            }
        }
    }

    fn write(&self, kind: LogKind, line: &[u8]) -> io::Result<u64> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(kind.file_name());
        let len = std::fs::metadata(&path).map_or(0, |metadata| metadata.len());
        if len > 0 && len + line.len() as u64 > self.cap {
            let mut older = path.clone().into_os_string();
            older.push(".1");
            std::fs::rename(&path, older)?;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        file.write_all(line)?;
        Ok(file.metadata()?.len())
    }

    /// Where the log `kind` ends now: none yet ends at 0.
    pub fn end(&self, kind: LogKind) -> u64 {
        std::fs::metadata(self.dir.join(kind.file_name())).map_or(0, |metadata| metadata.len())
    }

    /// The log's last complete line, for counting on from it.
    pub fn last_line(&self, kind: LogKind) -> Option<String> {
        let mut file = File::open(self.dir.join(kind.file_name())).ok()?;
        let len = file.metadata().ok()?.len();
        let from = len.saturating_sub(256 * 1024);
        file.seek(SeekFrom::Start(from)).ok()?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail).ok()?;
        let text = String::from_utf8_lossy(&tail);
        let complete = text.rsplit_once('\n')?.0;
        complete.lines().last().map(str::to_owned)
    }
}

/// The complete lines `path` holds from `from` on, about `max_bytes` of them, but always a
/// whole first line; a line still being written is left for the next read. A missing file has
/// no lines, and is read to its end.
pub fn read(path: &Path, from: LogFrom, max_bytes: usize) -> io::Result<LogRead> {
    let offset = match from {
        LogFrom::Tail(bytes) => tail_start(path, bytes)?,
        LogFrom::Offset(offset) => offset,
    };
    read_since(path, offset, max_bytes)
}

fn read_since(path: &Path, offset: u64, max_bytes: usize) -> io::Result<LogRead> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(LogRead {
                end: true,
                ..LogRead::default()
            });
        }
        Err(error) => return Err(error),
    };
    let len = file.metadata()?.len();
    let (offset, rotated) = if offset > len {
        (0, true)
    } else {
        (offset, false)
    };
    let mut file = BufReader::new(file);
    file.seek(SeekFrom::Start(offset))?;
    let mut buf = Vec::new();
    (&mut file).take(max_bytes as u64).read_to_end(&mut buf)?;
    if !buf.contains(&b'\n') {
        file.read_until(b'\n', &mut buf)?;
    }
    let end = offset + buf.len() as u64 >= len;
    let Some(last) = buf.iter().rposition(|&b| b == b'\n') else {
        return Ok(LogRead {
            lines: Vec::new(),
            next: offset,
            rotated,
            end,
        });
    };
    let lines = (buf[..last].split(|&b| b == b'\n'))
        .filter(|line| !line.is_empty())
        .map(|line| String::from_utf8_lossy(line).into_owned())
        .collect();
    Ok(LogRead {
        lines,
        next: offset + last as u64 + 1,
        rotated,
        end,
    })
}

/// Where to read `path` from for its newest lines, about `bytes` of them: the start of the
/// first whole line among its last `bytes`. A missing file starts at 0.
fn tail_start(path: &Path, bytes: u64) -> io::Result<u64> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    let len = file.metadata()?.len();
    if len <= bytes {
        return Ok(0);
    }
    let before = len - bytes - 1;
    file.seek(SeekFrom::Start(before))?;
    let mut buf = Vec::new();
    file.take(bytes + 1).read_to_end(&mut buf)?;
    Ok((buf.iter().position(|&b| b == b'\n')).map_or(len, |at| before + at as u64 + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("KOYO_TARGET_DIR")).join("test-logs");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let _ = std::fs::remove_file(&path);
        path
    }

    fn lines(path: &Path, from: LogFrom) -> Vec<String> {
        read(path, from, 1024).unwrap().lines
    }

    #[test]
    fn the_tail_starts_at_a_whole_line() {
        let path = scratch("tail-start.jsonl");
        assert_eq!(tail_start(&path, 4).unwrap(), 0, "no file yet");
        std::fs::write(&path, b"aa\nbb\ncc\n").unwrap();
        assert_eq!(tail_start(&path, 4).unwrap(), 6);
        assert_eq!(
            tail_start(&path, 6).unwrap(),
            3,
            "a line starting at the cut is whole"
        );
        assert_eq!(tail_start(&path, 100).unwrap(), 0);
        assert_eq!(lines(&path, LogFrom::Tail(4)), ["cc"]);
        let end = read(&path, LogFrom::Tail(0), 0).unwrap();
        assert_eq!(
            (end.next, end.end),
            (9, true),
            "an empty tail is where it ends"
        );
    }

    #[test]
    fn a_reader_gets_only_new_complete_lines() {
        let path = scratch("read-since.jsonl");
        let none = read(&path, LogFrom::Offset(0), 1024).unwrap();
        assert_eq!(
            (none.lines.len(), none.next, none.end),
            (0, 0, true),
            "no file yet"
        );
        let mut file = File::create(&path).unwrap();
        file.write_all(b"{\"a\":1}\n{\"a\":2}\n{\"a\":").unwrap();
        let first = read(&path, LogFrom::Offset(0), 1024).unwrap();
        assert_eq!(first.lines, ["{\"a\":1}", "{\"a\":2}"]);
        assert!(first.end, "a line being written is left for later");
        assert!(lines(&path, LogFrom::Offset(first.next)).is_empty());
        file.write_all(b"3}\n").unwrap();
        let second = read(&path, LogFrom::Offset(first.next), 1024).unwrap();
        assert_eq!(second.lines, ["{\"a\":3}"]);
        assert!(!second.rotated);
        std::fs::write(&path, b"{\"b\":1}\n").unwrap();
        let after = read(&path, LogFrom::Offset(second.next), 1024).unwrap();
        assert!(after.rotated);
        assert_eq!(after.lines, ["{\"b\":1}"]);
    }

    #[test]
    fn a_read_stops_near_its_bytes_but_on_a_whole_line() {
        let path = scratch("read-bytes.jsonl");
        std::fs::write(&path, b"aaaaaaaa\nbb\ncc\n").unwrap();
        let first = read(&path, LogFrom::Offset(0), 4).unwrap();
        assert_eq!(
            (first.lines, first.end),
            (vec!["aaaaaaaa".to_owned()], false)
        );
        let rest = read(&path, LogFrom::Offset(first.next), 4).unwrap();
        assert_eq!((rest.lines, rest.end), (vec!["bb".to_owned()], false));
        let last = read(&path, LogFrom::Offset(rest.next), 64).unwrap();
        assert_eq!((last.lines, last.end), (vec!["cc".to_owned()], true));
    }

    #[test]
    fn lines_append_and_a_full_log_rotates_once() {
        let dir = Path::new(env!("KOYO_TARGET_DIR")).join("test-journal");
        let _ = std::fs::remove_dir_all(&dir);
        let journal = Journal {
            dir: dir.clone(),
            cap: 40,
        };
        assert_eq!(journal.last_line(LogKind::Commands), None);
        let first = journal
            .append(LogKind::Commands, &serde_json::json!({ "id": 1 }))
            .unwrap();
        journal
            .append(LogKind::Commands, &serde_json::json!({ "id": 2 }))
            .unwrap();
        assert_eq!(
            journal.last_line(LogKind::Commands).as_deref(),
            Some("{\"id\":2}")
        );
        let path = dir.join(LogKind::Commands.file_name());
        assert_eq!(lines(&path, LogFrom::Offset(first)), ["{\"id\":2}"]);
        journal.append(
            LogKind::Commands,
            &serde_json::json!({ "id": 3, "pad": "xxxxxxxx" }),
        );
        assert!(dir.join("commands.jsonl.1").exists());
        assert_eq!(lines(&path, LogFrom::Offset(0)).len(), 1);
    }
}
