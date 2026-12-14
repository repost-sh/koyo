//! Symbols for Legacy Computing, U+1FB00 to U+1FBEF, after Ghostty's
//! `draw/symbols_for_legacy_computing.zig`: sextants, smooth mosaics (`mosaic`), wedges,
//! eighths, shades, hatches, diagonals and circle segments.

use crate::blocks::{self, Align};
use crate::canvas::{Canvas, Fraction, MEDIUM, ON};
use crate::geometry::{self, At, at};
use crate::lines::{self, Corner, Lines};
use crate::mosaic;

/// An edge of the cell, Ghostty's `Edge`.
#[derive(Clone, Copy)]
enum Edge {
    Top,
    Left,
    Bottom,
    Right,
}

pub(crate) fn draw(cp: u32, canvas: &mut Canvas) {
    let eighth = 0.125;
    match cp {
        0x1FB00..=0x1FB3B => sextants(cp, canvas),
        0x1FB3C..=0x1FB67 => mosaic::draw(cp, canvas),
        0x1FB68..=0x1FB6F => {
            let edge = [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom][(cp % 4) as usize];
            edge_triangle(canvas, edge);
            if cp <= 0x1FB6B {
                canvas.invert();
            }
        }
        0x1FB70..=0x1FB75 => {
            let n = cp + 1 - 0x1FB70;
            let (x0, x1) = (Fraction::eighths(n), Fraction::eighths(n + 1));
            canvas.fill(x0, x1, Fraction::ZERO, Fraction::FULL);
        }
        0x1FB76..=0x1FB7B => strip(canvas, cp + 1 - 0x1FB76),
        0x1FB7C..=0x1FB80 => {
            let (sides, ends) = match cp {
                0x1FB7C => (Align::Left, Align::Lower),
                0x1FB7D => (Align::Left, Align::Upper),
                0x1FB7E => (Align::Right, Align::Upper),
                0x1FB7F => (Align::Right, Align::Lower),
                _ => (Align::Upper, Align::Lower),
            };
            let size = |align| match align {
                Align::Left | Align::Right => (eighth, 1.),
                Align::Upper | Align::Lower => (1., eighth),
            };
            let (w, h) = size(sides);
            blocks::block(canvas, sides, w, h);
            let (w, h) = size(ends);
            blocks::block(canvas, ends, w, h);
        }
        0x1FB81 => {
            for n in [0, 2, 4, 7] {
                strip(canvas, n);
            }
        }
        0x1FB82..=0x1FB86 => {
            let height = [0.25, 0.375, 0.625, 0.75, 0.875][(cp - 0x1FB82) as usize];
            blocks::block(canvas, Align::Upper, 1., height);
        }
        0x1FB87..=0x1FB8B => {
            let width = [0.25, 0.375, 0.625, 0.75, 0.875][(cp - 0x1FB87) as usize];
            blocks::block(canvas, Align::Right, width, 1.);
        }
        0x1FB8C => blocks::shaded(canvas, Align::Left, 0.5, 1., MEDIUM),
        0x1FB8D => blocks::shaded(canvas, Align::Right, 0.5, 1., MEDIUM),
        0x1FB8E => blocks::shaded(canvas, Align::Upper, 1., 0.5, MEDIUM),
        0x1FB8F => blocks::shaded(canvas, Align::Lower, 1., 0.5, MEDIUM),
        0x1FB90..=0x1FB94 => shade_and_half(cp, canvas),
        0x1FB95 => checkerboard(canvas, 0),
        0x1FB96 => checkerboard(canvas, 1),
        0x1FB97 => {
            let (w, h) = (canvas.width as i32, canvas.height as i32);
            canvas.rect(0, h / 4, w, 2 * h / 4, ON);
            canvas.rect(0, 3 * h / 4, w, h, ON);
        }
        0x1FB98 | 0x1FB99 => hatch(canvas, cp == 0x1FB98),
        0x1FB9A => {
            edge_triangle(canvas, Edge::Top);
            edge_triangle(canvas, Edge::Bottom);
        }
        0x1FB9B => {
            edge_triangle(canvas, Edge::Left);
            edge_triangle(canvas, Edge::Right);
        }
        0x1FB9C => blocks::corner_triangle(canvas, Corner::TopLeft, MEDIUM),
        0x1FB9D => blocks::corner_triangle(canvas, Corner::TopRight, MEDIUM),
        0x1FB9E => blocks::corner_triangle(canvas, Corner::BottomRight, MEDIUM),
        0x1FB9F => blocks::corner_triangle(canvas, Corner::BottomLeft, MEDIUM),
        0x1FBA0..=0x1FBAE => corner_diagonals(canvas, CORNER_LINES[(cp - 0x1FBA0) as usize]),
        0x1FBAF => lines::lines(canvas, Lines::of(*b"2121")),
        0x1FBBD => {
            lines::diagonal_rising(canvas);
            lines::diagonal_falling(canvas);
            canvas.invert();
        }
        0x1FBBE => {
            corner_diagonals(canvas, *b"0001");
            canvas.invert();
        }
        0x1FBBF => {
            corner_diagonals(canvas, *b"1111");
            canvas.invert();
        }
        0x1FBCE => blocks::block(canvas, Align::Left, 2. / 3., 1.),
        0x1FBCF => blocks::block(canvas, Align::Left, 1. / 3., 1.),
        0x1FBD0..=0x1FBDF => cell_diagonals(cp, canvas),
        0x1FBE0..=0x1FBEF => circles(cp, canvas),
        _ => {}
    }
}

/// Ghostty's `draw1FB00_1FB3B`: the sextants, in the order Unicode skips the two that are
/// half blocks.
fn sextants(cp: u32, canvas: &mut Canvas) {
    let index = cp - 0x1FB00;
    let bits = index + index / 0x14 + 1;
    let (zero, half, full) = (Fraction::ZERO, Fraction::HALF, Fraction::FULL);
    let rows = [
        (zero, Fraction::THIRD),
        (Fraction::THIRD, Fraction::TWO_THIRDS),
        (Fraction::TWO_THIRDS, full),
    ];
    for (n, (y0, y1)) in rows.iter().enumerate() {
        if bits & (1 << (2 * n)) != 0 {
            canvas.fill(zero, half, *y0, *y1);
        }
        if bits & (1 << (2 * n + 1)) != 0 {
            canvas.fill(half, full, *y0, *y1);
        }
    }
}

/// The horizontal eighth `n` of the cell, Ghostty's `draw1FB76_1FB7B`.
fn strip(canvas: &mut Canvas, n: u32) {
    let (y0, y1) = (Fraction::eighths(n), Fraction::eighths(n + 1));
    canvas.fill(Fraction::ZERO, Fraction::FULL, y0, y1);
}

/// U+1FB90 to U+1FB94: a medium shade, with a half block over it for all but the first.
fn shade_and_half(cp: u32, canvas: &mut Canvas) {
    if cp == 0x1FB93 {
        return;
    }
    blocks::full(canvas, MEDIUM);
    match cp {
        0x1FB91 => blocks::block(canvas, Align::Upper, 1., 0.5),
        0x1FB92 => blocks::block(canvas, Align::Lower, 1., 0.5),
        0x1FB94 => blocks::block(canvas, Align::Right, 0.5, 1.),
        _ => {}
    }
}

/// U+1FBA0 to U+1FBAE: which of the lines from the top or bottom middle to the left or right
/// middle each draws, top left, top right, bottom left, bottom right.
const CORNER_LINES: [[u8; 4]; 15] = [
    *b"1000", *b"0100", *b"0010", *b"0001", *b"1010", *b"0101", *b"0011", *b"1100", *b"1001",
    *b"0110", *b"0111", *b"1011", *b"1101", *b"1110", *b"1111",
];

/// Ghostty's `cornerDiagonalLines`.
fn corner_diagonals(canvas: &mut Canvas, corners: [u8; 4]) {
    let (w, h, t) = (canvas.w(), canvas.h(), canvas.t());
    let cx = f64::from(canvas.width.div_ceil(2));
    let cy = f64::from(canvas.height.div_ceil(2));
    let ends = [
        (at(cx, 0.), at(0., cy)),
        (at(cx, 0.), at(w, cy)),
        (at(cx, h), at(0., cy)),
        (at(cx, h), at(w, cy)),
    ];
    for (on, (from, to)) in corners.iter().zip(ends) {
        if *on == b'1' {
            canvas.line(from, to, t);
        }
    }
}

/// Ghostty's `edgeTriangle`: from the cell's middle to the two corners of `edge`.
fn edge_triangle(canvas: &mut Canvas, edge: Edge) {
    let (w, h) = (canvas.w(), canvas.h());
    let middle = at((w / 2.).round(), (h / 2.).round());
    let (a, b) = match edge {
        Edge::Top => (at(w, 0.), at(0., 0.)),
        Edge::Left => (at(0., 0.), at(0., h)),
        Edge::Bottom => (at(0., h), at(w, h)),
        Edge::Right => (at(w, h), at(w, 0.)),
    };
    canvas.polygon(vec![middle, a, b], ON);
}

/// Ghostty's `checkerboardFill`: four squares across, and as many down as keep them square.
fn checkerboard(canvas: &mut Canvas, parity: u32) {
    let (w, h) = (canvas.width, canvas.height);
    let across = 4;
    let down = (4. * canvas.h() / canvas.w()).round() as u32;
    for x in 0..across {
        let (x0, x1) = (w * x / across, w * (x + 1) / across);
        for y in 0..down {
            let (y0, y1) = (h * y / down, h * (y + 1) / down);
            if (x + y) % 2 == parity {
                canvas.rect(x0 as i32, y0 as i32, x1 as i32, y1 as i32, ON);
            }
        }
    }
}

/// Ghostty's `draw1FB98` (`falling`) and `draw1FB99`: diagonal lines across the cell, as many
/// as fit two line widths apart, clipped to it.
fn hatch(canvas: &mut Canvas, falling: bool) {
    let (w, h, t) = (canvas.w(), canvas.h(), canvas.t());
    let count = canvas.width / (2 * canvas.thickness.max(1));
    let stride = (w / f64::from(count.max(1))).round();
    for i in -(count as i32)..=count as i32 {
        let near = f64::from(i) * stride;
        let (top, bottom) = if falling { (near, w + near) } else { (w + near, near) };
        canvas.line(at(top, 0.), at(bottom, h), t);
    }
    canvas.clip();
}

/// Where a cell diagonal starts or ends: a fraction across and a fraction down.
fn spot(canvas: &Canvas, across: f64, down: f64) -> At {
    at(canvas.w() * across, canvas.h() * down)
}

/// Ghostty's `cellDiagonal` lines of U+1FBD0 to U+1FBDF, each from one spot to another, the
/// last eight two lines through a middle spot.
fn cell_diagonals(cp: u32, canvas: &mut Canvas) {
    const PATHS: [[(f64, f64); 3]; 16] = [
        [(1., 0.5), (0., 1.), (0., 1.)],
        [(1., 0.), (0., 0.5), (0., 0.5)],
        [(0., 0.), (1., 0.5), (1., 0.5)],
        [(0., 0.5), (1., 1.), (1., 1.)],
        [(0., 0.), (0.5, 1.), (0.5, 1.)],
        [(0.5, 0.), (1., 1.), (1., 1.)],
        [(1., 0.), (0.5, 1.), (0.5, 1.)],
        [(0.5, 0.), (0., 1.), (0., 1.)],
        [(0., 0.), (0.5, 0.5), (1., 0.)],
        [(1., 0.), (0.5, 0.5), (1., 1.)],
        [(0., 1.), (0.5, 0.5), (1., 1.)],
        [(0., 0.), (0.5, 0.5), (0., 1.)],
        [(0., 0.), (0.5, 1.), (1., 0.)],
        [(1., 0.), (0., 0.5), (1., 1.)],
        [(0., 1.), (0.5, 0.), (1., 1.)],
        [(0., 0.), (1., 0.5), (0., 1.)],
    ];
    let t = canvas.t();
    let [a, b, c] = PATHS[(cp - 0x1FBD0) as usize].map(|(x, y)| spot(canvas, x, y));
    canvas.line(a, b, t);
    if b != c {
        canvas.line(b, c, t);
    }
}

/// U+1FBE0 to U+1FBEF: circle segments about a spot on the cell's edge, and quarter blocks.
fn circles(cp: u32, canvas: &mut Canvas) {
    let (filled, across, down) = match cp {
        0x1FBE0 => (false, 0.5, 0.),
        0x1FBE1 => (false, 1., 0.5),
        0x1FBE2 => (false, 0.5, 1.),
        0x1FBE3 => (false, 0., 0.5),
        0x1FBE4..=0x1FBE7 => {
            let align = [Align::Upper, Align::Lower, Align::Left, Align::Right];
            blocks::block(canvas, align[(cp - 0x1FBE4) as usize], 0.5, 0.5);
            return;
        }
        0x1FBE8 => (true, 0.5, 0.),
        0x1FBE9 => (true, 1., 0.5),
        0x1FBEA => (true, 0.5, 1.),
        0x1FBEB => (true, 0., 0.5),
        0x1FBEC => (true, 1., 0.),
        0x1FBED => (true, 0., 1.),
        0x1FBEE => (true, 1., 1.),
        _ => (true, 0., 0.),
    };
    circle(canvas, across, down, filled);
}

/// Ghostty's `circle`: a circle half the cell's shorter side across about the spot, filled or
/// a light line, clipped to the cell.
pub(crate) fn circle(canvas: &mut Canvas, across: f64, down: f64, filled: bool) {
    let center = spot(canvas, across, down);
    let r = 0.5 * canvas.w().min(canvas.h());
    if filled {
        canvas.polygon(geometry::circle(center, r), ON);
    } else {
        let t = canvas.t();
        canvas.ring(geometry::circle(center, r), geometry::circle(center, r - t));
    }
    canvas.clip();
}
