//! A terminal's look on every device, the Mac's renderer (`koyo-term`) and the phone's
//! (`koyo-phone`, which hands it to its Metal renderer): what it draws itself rather than take
//! from its font, after Ghostty's sprite font (`src/font/sprite`), the cell it draws in, and its
//! default colours (`colors`).
//!
//! A sprite is shapes in its cell's device pixels, so lines join across cells and blocks tile
//! without a seam at any scale: box drawing, U+2500 to U+257F; block elements, U+2580 to
//! U+259F; the geometric shapes Ghostty draws, U+25E2 to U+25E5, U+25F8 to U+25FA and U+25FF;
//! Symbols for Legacy Computing, U+1FB00 to U+1FBEF, and its supplement's, U+1CC1B to U+1CEAF;
//! and the Powerline glyphs, U+E0B0 to U+E0BF, U+E0D2 and U+E0D4. `RANGES` lists them.

mod blocks;
mod canvas;
mod colors;
mod geometry;
mod legacy;
mod lines;
mod metrics;
mod mosaic;
mod octants;
mod powerline;
mod supplement;

#[cfg(test)]
mod tests;

pub use colors::{Colors, DARK, LIGHT};
pub use metrics::{Font, LINE_HEIGHT, Metrics};

/// A cell to draw a sprite in, in device pixels, and how thick its light lines are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cell {
    pub width: u32,
    pub height: u32,
    pub thickness: u32,
}

impl Cell {
    /// A cell `width` by `height`, its light lines an eighth of its width, at least a pixel.
    pub fn new(width: u32, height: u32) -> Cell {
        Cell {
            width,
            height,
            thickness: (f64::from(width) / 8.).round().max(1.) as u32,
        }
    }
}

/// A point in a cell's device pixels, from its top left, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// What a sprite fills, in its cell's device pixels, at `alpha` of the text's colour. A shape
/// may reach a little past its cell, as a diagonal does to meet the next one; never more than
/// a quarter of the cell's size.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Whole pixels, `left..right` across and `top..bottom` down.
    Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        alpha: u8,
    },
    /// Closed contours filled by the nonzero rule: a contour that runs the other way round
    /// from its outline is a hole in it.
    Path { contours: Vec<Vec<Point>>, alpha: u8 },
}

/// The characters drawn as sprites.
pub const RANGES: [(char, char); 18] = [
    ('\u{2500}', '\u{259F}'),
    ('\u{25E2}', '\u{25E5}'),
    ('\u{25F8}', '\u{25FA}'),
    ('\u{25FF}', '\u{25FF}'),
    ('\u{E0B0}', '\u{E0BF}'),
    ('\u{E0D2}', '\u{E0D2}'),
    ('\u{E0D4}', '\u{E0D4}'),
    ('\u{1CC1B}', '\u{1CC1E}'),
    ('\u{1CC21}', '\u{1CC3F}'),
    ('\u{1CD00}', '\u{1CDE5}'),
    ('\u{1CE00}', '\u{1CE01}'),
    ('\u{1CE0B}', '\u{1CE0C}'),
    ('\u{1CE16}', '\u{1CE19}'),
    ('\u{1CE51}', '\u{1CEAF}'),
    ('\u{1FB00}', '\u{1FBAF}'),
    ('\u{1FBBD}', '\u{1FBBF}'),
    ('\u{1FBCE}', '\u{1FBCF}'),
    ('\u{1FBD0}', '\u{1FBEF}'),
];

/// Whether `c` is drawn as a sprite.
pub fn is_sprite(c: char) -> bool {
    RANGES
        .iter()
        .any(|&(first, last)| (first..=last).contains(&c))
}

/// The shapes of `c` in `cell`; `None` when the font draws it.
pub fn draw(c: char, cell: Cell) -> Option<Vec<Shape>> {
    if !is_sprite(c) {
        return None;
    }
    let cp = u32::from(c);
    let mut canvas = canvas::Canvas::new(cell);
    match cp {
        0x2500..=0x257F => lines::draw(cp, &mut canvas),
        0x2580..=0x25FF => blocks::draw(cp, &mut canvas),
        0xE0B0..=0xE0D4 => powerline::draw(cp, &mut canvas),
        0x1CC00..=0x1CEBF => supplement::draw(cp, &mut canvas),
        _ => legacy::draw(cp, &mut canvas),
    }
    Some(canvas.shapes())
}
