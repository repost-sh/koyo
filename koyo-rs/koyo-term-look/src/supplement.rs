//! Symbols for Legacy Computing Supplement, U+1CC1B to U+1CEAF, after Ghostty's
//! `draw/symbols_for_legacy_computing_supplement.zig`: octants (`octants`), separated
//! quadrants and sextants, circle pieces, line ends and quarter blocks.

use crate::canvas::{Canvas, Fraction, ON};
use crate::geometry::{At, at, cubic};
use crate::legacy;
use crate::lines::{self, Corner, Lines};
use crate::octants;

pub(crate) fn draw(cp: u32, canvas: &mut Canvas) {
    let (width, height, thick) = (
        canvas.width as i32,
        canvas.height as i32,
        canvas.thickness as i32,
    );
    match cp {
        0x1CD00..=0x1CDE5 => octants::draw(cp, canvas),
        0x1CC21..=0x1CC2F => separated_quadrants(cp - 0x1CC20, canvas),
        0x1CC30..=0x1CC3F => {
            let (cells_x, cells_y, across, down, corner) = PIECES[(cp - 0x1CC30) as usize];
            circle_piece(canvas, [cells_x, cells_y, across, down], corner);
        }
        0x1CC1B | 0x1CC1C => {
            lines::lines(canvas, Lines::of(*b"0101"));
            let (top, bottom) = if cp == 0x1CC1B { (0, height / 2) } else { (height / 2, height) };
            canvas.rect(width - thick, top, width, bottom, ON);
        }
        0x1CC1D => {
            canvas.rect(0, 0, width, thick, ON);
            canvas.rect(0, 0, thick, height / 2, ON);
        }
        0x1CC1E => {
            canvas.rect(0, height - thick, width, height, ON);
            canvas.rect(0, height / 2, thick, height, ON);
        }
        0x1CE00 => {
            legacy::circle(canvas, 0., 0.5, false);
            legacy::circle(canvas, 1., 0.5, false);
        }
        0x1CE01 => {
            legacy::circle(canvas, 0.5, 0., false);
            legacy::circle(canvas, 0.5, 1., false);
        }
        0x1CE0B => {
            circle_piece(canvas, [0., 0., 1., 0.5], Corner::TopLeft);
            circle_piece(canvas, [0., 0., 1., 0.5], Corner::BottomLeft);
        }
        0x1CE0C => {
            circle_piece(canvas, [1., 0., 1., 0.5], Corner::TopRight);
            circle_piece(canvas, [1., 0., 1., 0.5], Corner::BottomRight);
        }
        0x1CE16..=0x1CE19 => {
            lines::lines(canvas, Lines::of(*b"1010"));
            let (left, right) = if cp <= 0x1CE17 { (width / 2, width) } else { (0, width / 2) };
            let (top, bottom) = if cp.is_multiple_of(2) { (0, thick) } else { (height - thick, height) };
            canvas.rect(left, top, right, bottom, ON);
        }
        0x1CE51..=0x1CE8F => separated_sextants(cp - 0x1CE50, canvas),
        0x1CE90..=0x1CEAF => {
            let [x0, x1, y0, y1] = quarters(cp - 0x1CE90);
            let q = Fraction::quarters;
            canvas.fill(q(x0), q(x1), q(y0), q(y1));
        }
        _ => {}
    }
}

/// U+1CC30 to U+1CC3F: where each piece's ellipse sits, in cells across and down, how many
/// cells it spans each way, and which quarter of it the piece is.
const PIECES: [(f64, f64, f64, f64, Corner); 16] = [
    (0., 0., 2., 2., Corner::TopLeft),
    (1., 0., 2., 2., Corner::TopLeft),
    (2., 0., 2., 2., Corner::TopRight),
    (3., 0., 2., 2., Corner::TopRight),
    (0., 1., 2., 2., Corner::TopLeft),
    (0., 0., 1., 1., Corner::TopLeft),
    (1., 0., 1., 1., Corner::TopRight),
    (3., 1., 2., 2., Corner::TopRight),
    (0., 2., 2., 2., Corner::BottomLeft),
    (0., 1., 1., 1., Corner::BottomLeft),
    (1., 1., 1., 1., Corner::BottomRight),
    (3., 2., 2., 2., Corner::BottomRight),
    (0., 3., 2., 2., Corner::BottomLeft),
    (1., 3., 2., 2., Corner::BottomLeft),
    (2., 3., 2., 2., Corner::BottomRight),
    (3., 3., 2., 2., Corner::BottomRight),
];

/// U+1CE90 to U+1CEAF: the quarters each fills, from and to across, then from and to down.
fn quarters(index: u32) -> [u32; 4] {
    const LONG: [[u32; 4]; 16] = [
        [2, 4, 3, 4],
        [1, 4, 3, 4],
        [0, 3, 3, 4],
        [0, 2, 3, 4],
        [0, 1, 2, 4],
        [0, 1, 1, 4],
        [0, 1, 0, 3],
        [0, 1, 0, 2],
        [0, 2, 0, 1],
        [0, 3, 0, 1],
        [1, 4, 0, 1],
        [2, 4, 0, 1],
        [3, 4, 0, 2],
        [3, 4, 0, 3],
        [3, 4, 1, 4],
        [3, 4, 2, 4],
    ];
    if index < 16 {
        [index % 4, index % 4 + 1, index / 4, index / 4 + 1]
    } else {
        LONG[(index - 16) as usize]
    }
}

/// Ghostty's `circlePiece`: a quarter of an ellipse `spans` cells across and down, from a
/// spot `cells` across and down from its corner, as a light line clipped to the cell.
fn circle_piece(canvas: &mut Canvas, [cells_x, cells_y, across, down]: [f64; 4], corner: Corner) {
    let (width, height) = (canvas.w(), canvas.h());
    let (wd, hg) = (width * across, height * down);
    let (xp, yp) = (width * cells_x, height * cells_y);
    let kappa = (std::f64::consts::SQRT_2 - 1.) * 4. / 3.;
    let (cw, ch) = (kappa * wd, kappa * hg);
    let thick = canvas.t();
    let ht = thick * 0.5;
    let p = |px: f64, py: f64| at(px - xp, py - yp);
    let [from, c1, c2, to]: [At; 4] = match corner {
        Corner::TopLeft => [
            p(wd, ht),
            p(wd - cw, ht),
            p(ht, hg - ch),
            p(ht, hg),
        ],
        Corner::TopRight => [
            p(wd, ht),
            p(wd + cw, ht),
            p(wd * 2. - ht, hg - ch),
            p(wd * 2. - ht, hg),
        ],
        Corner::BottomLeft => [
            p(ht, hg),
            p(ht, hg + ch),
            p(wd - cw, hg * 2. - ht),
            p(wd, hg * 2. - ht),
        ],
        Corner::BottomRight => [
            p(wd * 2. - ht, hg),
            p(wd * 2. - ht, hg + ch),
            p(wd + cw, hg * 2. - ht),
            p(wd, hg * 2. - ht),
        ],
    };
    let mut path = vec![from];
    cubic(&mut path, from, c1, c2, to);
    canvas.stroke(&path, thick);
    canvas.clip();
}

/// The gap round separated blocks in a cell `width` wide, Ghostty's `gap`: a twelfth of it,
/// at least a pixel; the gap between two is twice it and what the halves leave over.
fn gaps(width: i32) -> i32 {
    (width / 12).max(1)
}

/// Ghostty's `draw1CC21_1CC2F`: quadrants with gaps round and between them.
fn separated_quadrants(bits: u32, canvas: &mut Canvas) {
    let (w, h) = (canvas.width as i32, canvas.height as i32);
    let gap = gaps(w);
    let mid_x = gap * 2 + w % 2;
    let mid_y = gap * 2 + h % 2;
    let bw = (w - gap * 2 - mid_x) / 2;
    let bh = (h - gap * 2 - mid_y) / 2;
    let xs = [gap, gap + bw + mid_x];
    let ys = [gap, gap + bh + mid_y];
    for n in 0..4 {
        if bits & (1 << n) != 0 {
            let (x, y) = (xs[n % 2], ys[n / 2]);
            canvas.rect(x, y, x + bw, y + bh, ON);
        }
    }
}

/// Ghostty's `draw1CE51_1CE8F`: sextants with gaps round and between them.
fn separated_sextants(bits: u32, canvas: &mut Canvas) {
    let (w, h) = (canvas.width as i32, canvas.height as i32);
    let gap = gaps(w);
    let mid_x = gap * 2 + w % 2;
    let mid_y = gap * 2 + (h % 3) / 2;
    let bw = (w - gap * 2 - mid_x) / 2;
    let bh = (h - gap * 2 - mid_y * 2).div_euclid(3);
    let middle = h - gap * 2 - mid_y * 2 - bh * 2;
    let xs = [gap, gap + bw + mid_x];
    let rows = [
        (gap, bh),
        (gap + bh + mid_y, middle),
        (gap + bh + mid_y + middle + mid_y, bh),
    ];
    for n in 0..6 {
        if bits & (1 << n) != 0 {
            let x = xs[n % 2];
            let (y, height) = rows[n / 2];
            canvas.rect(x, y, x + bw, y + height, ON);
        }
    }
}
