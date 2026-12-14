//! A terminal's screen as the phone hands it to a renderer: the engine's [`Frame`] packed into
//! bytes, a version first, so a renderer in another language draws it without the engine. Only
//! the rows that changed since the frame packed before it are carried: a renderer keeps the
//! rest, and updates only those. The format is `include/koyo_phone.h`'s to state; this module
//! writes it ([`pack`]) and is its reference reader ([`unpack`]). Every number is
//! little-endian.
//!
//! - `u16` version, [`VERSION`].
//! - The host's key, 32 bytes; the terminal's handle, `u16` length then UTF-8.
//! - `u64` the frame's sequence.
//! - `u16` columns, `u16` rows: the grid drawn.
//! - `u8` flags: [`LEADS_ELSEWHERE`], [`ALT_SCREEN`], [`MOUSE_TRACKING`], [`HAS_CURSOR`].
//! - The default foreground and background, 3 bytes each; the cursor's color, a color.
//! - With [`HAS_CURSOR`]: `u16` column, `u16` row, `u8` shape (0 block, 1 bar, 2 underline,
//!   3 hollow block), `u8` cursor flags (1 visible, 2 blinking, 4 on a wide character's tail,
//!   8 at a password prompt).
//! - The title, `u16` length then UTF-8.
//! - `u16` the rows carried, every row when the frame is the first or its grid changed, and
//!   each in turn, top to bottom: `u16` its index, `u8` row flags (1 wrapped onto the next row,
//!   2 a prompt, 4 a prompt's continuation), `u16` runs, and each run: `u16` first column, `u16` cells, a foreground,
//!   a background and an underline color, `u8` underline (0 none, 1 single, 2 double,
//!   3 curly, 4 dotted, 5 dashed), `u16` attributes (1 bold, 2 italic, 4 faint, 8 blink,
//!   16 inverse, 32 invisible, 64 strikethrough, 128 overline, 256 selected), then each cell:
//!   a `u8` whose high bit says the cell starts a character two cells wide and whose low seven
//!   bits are the length of its text, then that UTF-8. A run's cells sit side by side from its
//!   first column; a cell no run covers is a blank in the default colors. A row not carried
//!   is as the frame before showed it.
//!
//! A color is 4 bytes: 0 for the default, then 3 ignored; or 1, then red, green and blue.

use koyo_gateway_wire::DeviceId;
use std::sync::Arc;

use koyo_term_engine::{
    Attrs, Cell, CursorFlags, CursorShape, Frame, Grapheme, Rgb, Row, RowKind, Underline, Width,
};
use koyo_term_api::Handle;

/// The format's number, first in every packed frame. It changes when the format does.
pub const VERSION: u16 = 2;

/// Another device leads the terminal's size: the grid is its, which the renderer scales.
pub const LEADS_ELSEWHERE: u8 = 1;
/// The program shows the alternate screen.
pub const ALT_SCREEN: u8 = 1 << 1;
/// The program tracks the mouse.
pub const MOUSE_TRACKING: u8 = 1 << 2;
/// A cursor follows the colors.
pub const HAS_CURSOR: u8 = 1 << 3;

/// The longest text a cell carries, in bytes; a longer cluster is cut at a character.
const CELL_TEXT: usize = 0x7f;
const WIDE: u8 = 0x80;

/// The attributes as the format numbers them.
const ATTRIBUTES: [(Attrs, u16); 9] = [
    (Attrs::BOLD, 1),
    (Attrs::ITALIC, 1 << 1),
    (Attrs::FAINT, 1 << 2),
    (Attrs::BLINK, 1 << 3),
    (Attrs::INVERSE, 1 << 4),
    (Attrs::INVISIBLE, 1 << 5),
    (Attrs::STRIKETHROUGH, 1 << 6),
    (Attrs::OVERLINE, 1 << 7),
    (Attrs::SELECTED, 1 << 8),
];

const CURSOR_FLAGS: [(CursorFlags, u8); 4] = [
    (CursorFlags::VISIBLE, 1),
    (CursorFlags::BLINKING, 1 << 1),
    (CursorFlags::AT_WIDE_TAIL, 1 << 2),
    (CursorFlags::PASSWORD_INPUT, 1 << 3),
];

/// `frame` of `terminal` on `host`, packed; `leads_elsewhere` when its grid is another
/// device's. It carries the rows that differ from `before`'s, the frame packed before it, or
/// every row when there's none or its grid was another: the engine keeps a row that didn't
/// change as it was, so most compare by their address alone.
pub fn pack(
    host: &DeviceId,
    terminal: &Handle,
    frame: &Frame,
    leads_elsewhere: bool,
    before: Option<&Frame>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + frame.rows.len() * usize::from(frame.cols) * 2);
    put_u16(&mut out, VERSION);
    out.extend_from_slice(host.as_bytes());
    put_text(&mut out, terminal.as_str());
    out.extend_from_slice(&frame.sequence.to_le_bytes());
    put_u16(&mut out, frame.cols);
    put_u16(
        &mut out,
        u16::try_from(frame.rows.len()).unwrap_or(u16::MAX),
    );
    let flags = [
        (leads_elsewhere, LEADS_ELSEWHERE),
        (frame.alt_screen, ALT_SCREEN),
        (frame.mouse_tracking, MOUSE_TRACKING),
        (frame.cursor.is_some(), HAS_CURSOR),
    ];
    out.push(
        flags
            .iter()
            .filter(|(on, _)| *on)
            .fold(0, |all, (_, bit)| all | bit),
    );
    out.extend_from_slice(&<[u8; 3]>::from(frame.foreground));
    out.extend_from_slice(&<[u8; 3]>::from(frame.background));
    put_color(&mut out, frame.cursor_color);
    if let Some(cursor) = frame.cursor {
        put_u16(&mut out, cursor.col);
        put_u16(&mut out, cursor.row);
        out.push(match cursor.shape {
            CursorShape::Block => 0,
            CursorShape::Bar => 1,
            CursorShape::Underline => 2,
            CursorShape::HollowBlock => 3,
        });
        let bits = CURSOR_FLAGS
            .iter()
            .filter(|(flag, _)| cursor.flags.contains(*flag));
        out.push(bits.fold(0, |all, (_, bit)| all | bit));
    }
    put_text(&mut out, &frame.title);
    let same_grid = before.filter(|before| {
        before.cols == frame.cols && before.rows.len() == frame.rows.len()
    });
    let carried: Vec<(usize, &Arc<Row>)> = (frame.rows.iter().enumerate())
        .filter(|(at, row)| same_grid.is_none_or(|before| before.rows[*at] != **row))
        .collect();
    put_u16(&mut out, u16::try_from(carried.len()).unwrap_or(u16::MAX));
    for (at, row) in carried {
        put_u16(&mut out, u16::try_from(at).unwrap_or(u16::MAX));
        out.push(
            u8::from(row.wrapped)
                | match row.kind {
                    RowKind::Output => 0,
                    RowKind::Prompt => 1 << 1,
                    RowKind::PromptContinuation => 1 << 2,
                },
        );
        let runs = runs(&row.cells);
        put_u16(&mut out, u16::try_from(runs.len()).unwrap_or(u16::MAX));
        for (first, cells) in runs {
            put_run(&mut out, first, cells);
        }
    }
    out
}

/// A cell that draws nothing: blank, in the default colors, with nothing set.
fn is_plain(cell: &Cell) -> bool {
    cell.grapheme.is_empty()
        && cell.fg.is_none()
        && cell.bg.is_none()
        && cell.underline == Underline::None
        && cell.attrs.is_empty()
        && cell.width == Width::Narrow
}

/// What a cell's run shares with its neighbours.
fn style(cell: &Cell) -> (Option<Rgb>, Option<Rgb>, Option<Rgb>, Underline, Attrs) {
    (
        cell.fg,
        cell.bg,
        cell.underline_color,
        cell.underline,
        cell.attrs,
    )
}

/// The runs of `cells` that draw something: each its first column and cells of one style.
fn runs(cells: &[Cell]) -> Vec<(u16, &[Cell])> {
    let mut runs = Vec::new();
    let mut at = 0;
    while at < cells.len() {
        if is_plain(&cells[at]) {
            at += 1;
            continue;
        }
        let first = at;
        while at < cells.len() && !is_plain(&cells[at]) && style(&cells[at]) == style(&cells[first])
        {
            at += 1;
        }
        runs.push((u16::try_from(first).unwrap_or(u16::MAX), &cells[first..at]));
    }
    runs
}

fn put_run(out: &mut Vec<u8>, first: u16, cells: &[Cell]) {
    let lead = &cells[0];
    put_u16(out, first);
    put_u16(out, u16::try_from(cells.len()).unwrap_or(u16::MAX));
    put_color(out, lead.fg);
    put_color(out, lead.bg);
    put_color(out, lead.underline_color);
    out.push(match lead.underline {
        Underline::None => 0,
        Underline::Single => 1,
        Underline::Double => 2,
        Underline::Curly => 3,
        Underline::Dotted => 4,
        Underline::Dashed => 5,
    });
    let attributes = ATTRIBUTES
        .iter()
        .filter(|(attr, _)| lead.attrs.contains(*attr));
    put_u16(out, attributes.fold(0, |all, (_, bit)| all | bit));
    let mut one = [0; 4];
    for cell in cells {
        let text: &str = match &cell.grapheme {
            Grapheme::Empty => "",
            Grapheme::Char(c) => c.encode_utf8(&mut one),
            Grapheme::Cluster(cluster) => cluster,
        };
        let mut len = text.len().min(CELL_TEXT);
        while !text.is_char_boundary(len) {
            len -= 1;
        }
        let wide = if cell.width == Width::Wide { WIDE } else { 0 };
        out.push(wide | u8::try_from(len).unwrap_or(0));
        out.extend_from_slice(&text.as_bytes()[..len]);
    }
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_text(out: &mut Vec<u8>, text: &str) {
    let mut len = text.len().min(usize::from(u16::MAX));
    while !text.is_char_boundary(len) {
        len -= 1;
    }
    put_u16(out, u16::try_from(len).unwrap_or(0));
    out.extend_from_slice(&text.as_bytes()[..len]);
}

fn put_color(out: &mut Vec<u8>, color: Option<Rgb>) {
    match color {
        Some(color) => {
            out.push(1);
            out.extend_from_slice(&<[u8; 3]>::from(color));
        }
        None => out.extend_from_slice(&[0; 4]),
    }
}

pub use read::{Unpacked, UnpackedCell, UnpackedCursor, UnpackedRow, UnpackedRun, unpack};
pub use sprite::pack_sprite;

mod read;
mod sprite;

#[cfg(test)]
mod tests;
