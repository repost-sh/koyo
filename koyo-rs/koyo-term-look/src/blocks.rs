//! Block elements, U+2580 to U+259F, after Ghostty's `draw/block.zig`, and the geometric
//! shapes Ghostty draws, U+25E2 to U+25E5, U+25F8 to U+25FA and U+25FF, after its
//! `draw/geometric_shapes.zig`.

use crate::canvas::{Canvas, DARK, Fraction, LIGHT, MEDIUM, ON};
use crate::geometry::at;
use crate::lines::Corner;

/// Where a block sits in its cell, Ghostty's `Alignment`: at the top or the bottom and
/// centred across, or at the left or the right and centred down.
#[derive(Clone, Copy)]
pub(crate) enum Align {
    Upper,
    Lower,
    Left,
    Right,
}

pub(crate) fn draw(cp: u32, canvas: &mut Canvas) {
    match cp {
        0x2580 => block(canvas, Align::Upper, 1., 0.5),
        0x2581..=0x2587 => block(canvas, Align::Lower, 1., f64::from(cp - 0x2580) / 8.),
        0x2588 => full(canvas, ON),
        0x2589..=0x258F => block(canvas, Align::Left, f64::from(0x2590 - cp) / 8., 1.),
        0x2590 => block(canvas, Align::Right, 0.5, 1.),
        0x2591 => full(canvas, LIGHT),
        0x2592 => full(canvas, MEDIUM),
        0x2593 => full(canvas, DARK),
        0x2594 => block(canvas, Align::Upper, 1., 0.125),
        0x2595 => block(canvas, Align::Right, 0.125, 1.),
        0x2596 => quadrant(canvas, *b"0010"),
        0x2597 => quadrant(canvas, *b"0001"),
        0x2598 => quadrant(canvas, *b"1000"),
        0x2599 => quadrant(canvas, *b"1011"),
        0x259A => quadrant(canvas, *b"1001"),
        0x259B => quadrant(canvas, *b"1110"),
        0x259C => quadrant(canvas, *b"1101"),
        0x259D => quadrant(canvas, *b"0100"),
        0x259E => quadrant(canvas, *b"0110"),
        0x259F => quadrant(canvas, *b"0111"),
        0x25E2 => corner_triangle(canvas, Corner::BottomRight, ON),
        0x25E3 => corner_triangle(canvas, Corner::BottomLeft, ON),
        0x25E4 => corner_triangle(canvas, Corner::TopLeft, ON),
        0x25E5 => corner_triangle(canvas, Corner::TopRight, ON),
        0x25F8 => corner_triangle_outline(canvas, Corner::TopLeft),
        0x25F9 => corner_triangle_outline(canvas, Corner::TopRight),
        0x25FA => corner_triangle_outline(canvas, Corner::BottomLeft),
        0x25FF => corner_triangle_outline(canvas, Corner::BottomRight),
        _ => {}
    }
}

/// A block `width` by `height` of the cell, Ghostty's `block`.
pub(crate) fn block(canvas: &mut Canvas, align: Align, width: f64, height: f64) {
    shaded(canvas, align, width, height, ON);
}

/// A block `width` by `height` of the cell at `alpha`, Ghostty's `blockShade`.
pub(crate) fn shaded(canvas: &mut Canvas, align: Align, width: f64, height: f64, alpha: u8) {
    let (cw, ch) = (canvas.width, canvas.height);
    let w = (canvas.w() * width).round() as u32;
    let h = (canvas.h() * height).round() as u32;
    let (center, middle) = (cw.saturating_sub(w) / 2, ch.saturating_sub(h) / 2);
    let (x, y) = match align {
        Align::Upper => (center, 0),
        Align::Lower => (center, ch.saturating_sub(h)),
        Align::Left => (0, middle),
        Align::Right => (cw.saturating_sub(w), middle),
    };
    canvas.sized(x as i32, y as i32, w as i32, h as i32, alpha);
}

/// The whole cell at `alpha`, Ghostty's `fullBlockShade`.
pub(crate) fn full(canvas: &mut Canvas, alpha: u8) {
    canvas.rect(0, 0, canvas.width as i32, canvas.height as i32, alpha);
}

/// Ghostty's `quadrant`: the quarters `filled` marks with `1`, top left, top right, bottom
/// left, bottom right.
pub(crate) fn quadrant(canvas: &mut Canvas, filled: [u8; 4]) {
    let (zero, half, full) = (Fraction::ZERO, Fraction::HALF, Fraction::FULL);
    let quarters = [
        (zero, half, zero, half),
        (half, full, zero, half),
        (zero, half, half, full),
        (half, full, half, full),
    ];
    for (on, (x0, x1, y0, y1)) in filled.iter().zip(quarters) {
        if *on == b'1' {
            canvas.fill(x0, x1, y0, y1);
        }
    }
}

/// The three corners of the triangle in `corner` of the cell.
fn corners(canvas: &Canvas, corner: Corner) -> [crate::geometry::At; 3] {
    let (w, h) = (canvas.w(), canvas.h());
    match corner {
        Corner::TopLeft => [at(0., 0.), at(0., h), at(w, 0.)],
        Corner::TopRight => [at(0., 0.), at(w, h), at(w, 0.)],
        Corner::BottomLeft => [at(0., 0.), at(0., h), at(w, h)],
        Corner::BottomRight => [at(0., h), at(w, h), at(w, 0.)],
    }
}

/// Half the cell, cut corner to corner, at `alpha`, Ghostty's `cornerTriangleShade`.
pub(crate) fn corner_triangle(canvas: &mut Canvas, corner: Corner, alpha: u8) {
    let points = corners(canvas, corner).to_vec();
    canvas.polygon(points, alpha);
}

/// The same triangle's outline, a light line inside it, Ghostty's `cornerTriangleOutline`.
fn corner_triangle_outline(canvas: &mut Canvas, corner: Corner) {
    let points = corners(canvas, corner).to_vec();
    let t = canvas.t();
    canvas.inner_stroke_closed(points, t);
}
