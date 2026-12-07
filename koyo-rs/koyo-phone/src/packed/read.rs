//! The packed frame's reference reader: what a renderer reads, read here as the format says
//! (`packed`), to prove the packing and to read a screen's text.

use koyo_gateway_wire::DeviceId;

use super::{HAS_CURSOR, VERSION, WIDE};

/// A packed frame, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpacked {
    pub host: DeviceId,
    pub terminal: String,
    pub sequence: u64,
    pub cols: u16,
    pub rows: u16,
    pub flags: u8,
    pub foreground: [u8; 3],
    pub background: [u8; 3],
    pub cursor_color: Option<[u8; 3]>,
    pub cursor: Option<UnpackedCursor>,
    pub title: String,
    pub lines: Vec<UnpackedRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnpackedCursor {
    pub col: u16,
    pub row: u16,
    pub shape: u8,
    pub flags: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpackedRow {
    pub flags: u8,
    pub runs: Vec<UnpackedRun>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpackedRun {
    pub first: u16,
    pub foreground: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
    pub underline_color: Option<[u8; 3]>,
    pub underline: u8,
    pub attributes: u16,
    pub cells: Vec<UnpackedCell>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpackedCell {
    pub wide: bool,
    pub text: String,
}

impl Unpacked {
    /// The screen's text, a line a row, a blank a space, each line's trailing blanks dropped.
    pub fn text(&self) -> String {
        let lines: Vec<String> = (self.lines.iter())
            .map(|row| {
                let mut line = vec![" ".to_owned(); usize::from(self.cols)];
                for run in &row.runs {
                    for (at, cell) in run.cells.iter().enumerate() {
                        if let Some(slot) = line.get_mut(usize::from(run.first) + at) {
                            slot.clone_from(&cell.text);
                        }
                    }
                }
                line.concat().trim_end().to_owned()
            })
            .collect();
        lines.join("\n")
    }
}

/// Reads a packed frame; why not when it doesn't read as one of [`VERSION`].
pub fn unpack(bytes: &[u8]) -> Result<Unpacked, String> {
    let mut at = Bytes { bytes, at: 0 };
    let version = at.u16()?;
    if version != VERSION {
        return Err(format!("a frame of version {version}, not {VERSION}"));
    }
    let host = DeviceId::from_bytes(at.array()?);
    let terminal = at.text()?;
    let sequence = u64::from_le_bytes(at.array()?);
    let (cols, rows, flags) = (at.u16()?, at.u16()?, at.u8()?);
    let (foreground, background) = (at.array()?, at.array()?);
    let cursor_color = at.color()?;
    let cursor = if flags & HAS_CURSOR == 0 {
        None
    } else {
        Some(UnpackedCursor {
            col: at.u16()?,
            row: at.u16()?,
            shape: at.u8()?,
            flags: at.u8()?,
        })
    };
    let title = at.text()?;
    let mut lines = Vec::with_capacity(usize::from(rows));
    for _ in 0..rows {
        let row_flags = at.u8()?;
        let count = at.u16()?;
        let mut runs = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            runs.push(at.run()?);
        }
        lines.push(UnpackedRow {
            flags: row_flags,
            runs,
        });
    }
    if at.at != bytes.len() {
        return Err(format!("{} bytes after the last row", bytes.len() - at.at));
    }
    Ok(Unpacked {
        host,
        terminal,
        sequence,
        cols,
        rows,
        flags,
        foreground,
        background,
        cursor_color,
        cursor,
        title,
        lines,
    })
}

struct Bytes<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bytes<'_> {
    fn take(&mut self, len: usize) -> Result<&[u8], String> {
        let end = self.at + len;
        let taken = self
            .bytes
            .get(self.at..end)
            .ok_or_else(|| format!("the frame ends at {} of {end} bytes", self.bytes.len()))?;
        self.at = end;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut array = [0; N];
        array.copy_from_slice(self.take(N)?);
        Ok(array)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn text(&mut self) -> Result<String, String> {
        let len = usize::from(self.u16()?);
        self.utf8(len)
    }

    fn utf8(&mut self, len: usize) -> Result<String, String> {
        String::from_utf8(self.take(len)?.to_vec()).map_err(|error| error.to_string())
    }

    fn color(&mut self) -> Result<Option<[u8; 3]>, String> {
        let [given, red, green, blue] = self.array()?;
        Ok((given == 1).then_some([red, green, blue]))
    }

    fn run(&mut self) -> Result<UnpackedRun, String> {
        let first = self.u16()?;
        let count = self.u16()?;
        let (foreground, background, underline_color) =
            (self.color()?, self.color()?, self.color()?);
        let underline = self.u8()?;
        let attributes = self.u16()?;
        let mut cells = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let head = self.u8()?;
            cells.push(UnpackedCell {
                wide: head & WIDE != 0,
                text: self.utf8(usize::from(head & !WIDE))?,
            });
        }
        Ok(UnpackedRun {
            first,
            foreground,
            background,
            underline_color,
            underline,
            attributes,
            cells,
        })
    }
}
