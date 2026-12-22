//! The raw bytes a terminal's program wrote, the last few megabytes of them, each with its
//! stream offset: what a client that was briefly away is caught up from, and what the MCP's
//! stream read pages through.

use std::collections::VecDeque;

use koyo_term_control::{ErrorCode, ProtocolError, StreamRead};

use crate::plain::{complete_len, plain};

/// A stream read's bytes when the caller doesn't say, and the most.
const STREAM_READ: usize = 64 * 1024;
const MAX_STREAM_READ: usize = 1 << 20;

/// Output read as text (`ReadStream`).
#[derive(Debug, PartialEq, Eq)]
pub struct TextRead {
    pub text: String,
    /// Where the following read starts.
    pub next: u64,
    /// Output between the offset asked for and the oldest held is gone.
    pub truncated: bool,
}

pub struct Ring {
    bytes: VecDeque<u8>,
    /// The stream offset of `bytes[0]`.
    start: u64,
    capacity: usize,
}

impl Ring {
    pub fn new(capacity: usize) -> Ring {
        Ring::from(capacity, 0)
    }

    /// An empty ring whose next byte has the offset `start`: the output of a program taken back
    /// from its holder, from where the screen shows it.
    pub fn from(capacity: usize, start: u64) -> Ring {
        Ring {
            bytes: VecDeque::with_capacity(capacity.min(1 << 20)),
            start,
            capacity,
        }
    }

    /// The offset the next byte will have.
    pub fn end(&self) -> u64 {
        self.start + self.bytes.len() as u64
    }

    /// The oldest offset still held.
    pub fn start(&self) -> u64 {
        self.start
    }

    pub fn append(&mut self, chunk: &[u8]) {
        if chunk.len() >= self.capacity {
            let skipped = chunk.len() - self.capacity;
            self.start += (self.bytes.len() + skipped) as u64;
            self.bytes.clear();
            self.bytes.extend(&chunk[skipped..]);
            return;
        }
        let over = (self.bytes.len() + chunk.len()).saturating_sub(self.capacity);
        if over > 0 {
            self.bytes.drain(..over);
            self.start += over as u64;
        }
        self.bytes.extend(chunk);
    }

    /// The bytes from `offset` on, at most `limit` of them, or `None` when the ring no
    /// longer reaches back that far (the caller then needs a snapshot).
    pub fn read(&self, offset: u64, limit: usize) -> Option<Vec<u8>> {
        if offset < self.start || offset > self.end() {
            return None;
        }
        let from = (offset - self.start) as usize;
        let to = from.saturating_add(limit).min(self.bytes.len());
        Some(self.bytes.range(from..to).copied().collect())
    }

    /// The output from `since` as text, at most `max` bytes of it, or the newest `max` when
    /// `None`, which start at a line; `None` when `since` is past the end. A read the limit
    /// cuts short ends after its last whole line, and none ends inside an escape sequence
    /// or a character.
    pub fn read_text(&self, since: Option<u64>, max: usize) -> Option<TextRead> {
        let (from, truncated) = match since {
            Some(since) if since > self.end() => return None,
            Some(since) => (since.max(self.start), since < self.start),
            None => (self.end().saturating_sub(max as u64).max(self.start), false),
        };
        let bytes = self.read(from, max)?;
        let newline = |bytes: &[u8]| bytes.iter().rposition(|&b| b == b'\n');
        let begin = match since {
            None if from > 0 => bytes
                .iter()
                .position(|&b| b == b'\n')
                .map_or(0, |at| at + 1),
            _ => 0,
        };
        let mut end = begin + complete_len(&bytes[begin..]);
        let cut_short = from + (bytes.len() as u64) < self.end();
        if cut_short {
            end = match newline(&bytes[begin..end]) {
                Some(at) => begin + at + 1,
                None if end == begin => bytes.len(),
                None => end,
            };
        }
        Some(TextRead {
            text: plain(&bytes[begin..end]),
            next: from + end as u64,
            truncated,
        })
    }

    /// The output from `since` as `ReadStream` answers it, `max_bytes` of it at most, else
    /// the read's default; refused past the end.
    pub fn stream(
        &self,
        since: Option<u64>,
        max_bytes: Option<u32>,
    ) -> Result<StreamRead, ProtocolError> {
        let max = max_bytes.map_or(STREAM_READ, |max| max as usize);
        match self.read_text(since, max.clamp(1, MAX_STREAM_READ)) {
            Some(read) => Ok(StreamRead {
                text: read.text,
                next: read.next,
                oldest: self.start,
                truncated: read.truncated,
            }),
            None => Err(ProtocolError::new(
                ErrorCode::InvalidArgument,
                format!("the output ends at {}", self.end()),
            )),
        }
    }

    /// Its newest whole lines, `lines` of them and `bytes` at most, whichever is fewer, at
    /// the offsets they have here: a line counts with its newline, and output that doesn't end
    /// in one ends in a line still. A ring that no longer starts at the output's start may
    /// start inside a line, which isn't kept. When the newest line alone is longer than
    /// `bytes`, its last `bytes`.
    pub fn tail(&self, lines: usize, bytes: usize) -> Ring {
        let len = self.bytes.len();
        let floor = len.saturating_sub(bytes);
        let unended = usize::from(self.bytes.back().is_some_and(|&byte| byte != b'\n'));
        let mut from = None;
        let mut newlines = 0;
        let mut whole = true;
        for at in (floor..len).rev() {
            if self.bytes[at] != b'\n' {
                continue;
            }
            if at + 1 < len {
                if newlines + unended > lines {
                    whole = false;
                    break;
                }
                from = Some(at + 1);
            }
            newlines += 1;
        }
        let starts_line = match floor {
            0 => self.start == 0,
            _ => self.bytes[floor - 1] == b'\n',
        };
        if whole && starts_line && newlines + unended <= lines {
            from = Some(floor);
        }
        let from = from.unwrap_or(floor);
        let mut tail = Ring::from(len - from, self.start + from as u64);
        tail.bytes.extend(self.bytes.range(from..));
        tail
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_tail_with_offsets() {
        let mut ring = Ring::new(8);
        ring.append(b"abcdef");
        assert_eq!((ring.start(), ring.end()), (0, 6));
        ring.append(b"ghij");
        assert_eq!((ring.start(), ring.end(), ring.len()), (2, 10, 8));
        assert_eq!(ring.read(2, 100).unwrap(), b"cdefghij");
        assert_eq!(ring.read(8, 100).unwrap(), b"ij");
        assert_eq!(ring.read(10, 100).unwrap(), b"");
        assert_eq!(ring.read(1, 100), None);
        assert_eq!(ring.read(11, 100), None);
        assert_eq!(ring.read(3, 2).unwrap(), b"de");
        assert_eq!(ring.read(8, usize::MAX).unwrap(), b"ij");
        ring.append(b"0123456789abcdef");
        assert_eq!((ring.start(), ring.end()), (18, 26));
        assert_eq!(ring.read(18, 100).unwrap(), b"89abcdef");
    }

    fn text(ring: &Ring, since: Option<u64>, max: usize) -> (String, u64, bool) {
        let read = ring.read_text(since, max).unwrap();
        (read.text, read.next, read.truncated)
    }

    #[test]
    fn reads_text_a_whole_line_at_a_time_from_where_the_last_read_ended() {
        let mut ring = Ring::new(64);
        ring.append(b"one\n\x1b[1mtwo\x1b[0m\nthree");
        assert_eq!(
            text(&ring, Some(0), 100),
            ("one\ntwo\nthree".into(), 21, false)
        );
        assert_eq!(text(&ring, Some(0), 12), ("one\n".into(), 4, false));
        assert_eq!(text(&ring, Some(4), 100), ("two\nthree".into(), 21, false));
        assert_eq!(text(&ring, Some(21), 100), (String::new(), 21, false));
        assert_eq!(ring.read_text(Some(22), 100), None);
        assert_eq!(text(&ring, None, 14), ("three".into(), 21, false));
        assert_eq!(
            text(&ring, None, 100),
            ("one\ntwo\nthree".into(), 21, false)
        );
        ring.append(b"\n\x1b[3");
        assert_eq!(text(&ring, Some(21), 100), ("\n".into(), 22, false));
    }

    fn tail(ring: &Ring, lines: usize, bytes: usize) -> (u64, String) {
        let tail = ring.tail(lines, bytes);
        let kept = tail.read(tail.start(), usize::MAX).unwrap();
        (tail.start(), String::from_utf8(kept).unwrap())
    }

    #[test]
    fn a_tail_keeps_the_newest_lines_at_their_offsets() {
        let mut ring = Ring::new(64);
        ring.append(b"zero\none\ntwo\nthree\n");
        assert_eq!(tail(&ring, 2, 64), (9, "two\nthree\n".into()));
        assert_eq!(tail(&ring, 9, 64), (0, "zero\none\ntwo\nthree\n".into()));
        ring.append(b"four");
        let unended = tail(&ring, 2, 64);
        assert_eq!(unended, (13, "three\nfour".into()), "a line still being written counts");
        assert_eq!(tail(&ring, 1, 64), (19, "four".into()));
    }

    #[test]
    fn a_tail_keeps_whole_lines_within_its_bytes() {
        let mut ring = Ring::new(64);
        ring.append(b"aaaa\nbbbb\ncccc\n");
        assert_eq!(tail(&ring, 9, 10), (5, "bbbb\ncccc\n".into()), "exactly two lines fit");
        assert_eq!(tail(&ring, 9, 9), (10, "cccc\n".into()));
        assert_eq!(tail(&ring, 9, 3), (12, "cc\n".into()), "a line longer than all is cut");
        let mut cut = Ring::new(8);
        cut.append(b"xx\nyyyyyyyy\nzz\n");
        let kept = (cut.start(), tail(&cut, 9, 64));
        assert_eq!(kept, (7, (12, "zz\n".into())), "the ring's first line may be cut");
    }

    #[test]
    fn says_when_output_asked_for_is_gone() {
        let mut ring = Ring::new(9);
        ring.append(b"a\nline two\n");
        assert_eq!(text(&ring, Some(0), 100), ("line two\n".into(), 11, true));
        assert_eq!(text(&ring, Some(2), 4), ("line".into(), 6, false));
    }
}
