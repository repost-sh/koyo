//! The Powerline glyphs, U+E0B0 to U+E0BF, U+E0D2 and U+E0D4, after Ghostty's
//! `draw/powerline.zig`: arrows, chevrons, half circles and slants that fill the cell, so a
//! prompt's segments meet without a seam.

use crate::canvas::{Canvas, ON};
use crate::geometry::{At, at, cubic};
use crate::lines;

pub(crate) fn draw(cp: u32, canvas: &mut Canvas) {
    let (w, h) = (canvas.w(), canvas.h());
    match cp {
        0xE0B0 => canvas.polygon(vec![at(0., 0.), at(w, h / 2.), at(0., h)], ON),
        0xE0B2 => canvas.polygon(vec![at(w, 0.), at(0., h / 2.), at(w, h)], ON),
        0xE0B8 => canvas.polygon(vec![at(0., 0.), at(w, h), at(0., h)], ON),
        0xE0BA => canvas.polygon(vec![at(w, 0.), at(w, h), at(0., h)], ON),
        0xE0BC => canvas.polygon(vec![at(0., 0.), at(w, 0.), at(0., h)], ON),
        0xE0BE => canvas.polygon(vec![at(0., 0.), at(w, 0.), at(w, h)], ON),
        0xE0B9 | 0xE0BF => lines::diagonal_falling(canvas),
        0xE0BB | 0xE0BD => lines::diagonal_rising(canvas),
        0xE0B1 | 0xE0B3 => {
            let t = canvas.t();
            canvas.stroke(&[at(0., 0.), at(w, h / 2.), at(0., h)], t);
        }
        0xE0B4 | 0xE0B6 => {
            let outline = half_circle(canvas, 0.);
            canvas.polygon(outline, ON);
        }
        0xE0B5 | 0xE0B7 => {
            let mut path = vec![at(0., 0.)];
            path.append(&mut half_circle(canvas, 1.));
            path.push(at(0., h));
            let t = canvas.t();
            canvas.inner_stroke_open(&path, t, 1.);
        }
        0xE0D2 | 0xE0D4 => {
            let half = canvas.t() / 2.;
            let upper = vec![at(0., 0.), at(w, 0.), at(w / 2., h / 2. - half), at(0., h / 2. - half)];
            let lower = vec![at(0., h), at(w, h), at(w / 2., h / 2. + half), at(0., h / 2. + half)];
            canvas.polygon(upper, ON);
            canvas.polygon(lower, ON);
        }
        _ => {}
    }
    if matches!(cp, 0xE0B3 | 0xE0B6 | 0xE0B7 | 0xE0D4) {
        canvas.flip_horizontal();
    }
}

/// The right half of a circle as wide as the cell allows, from `(edge, 0)` round to
/// `(edge, h)` with straight sides between its quarters, Ghostty's `drawE0B4`.
fn half_circle(canvas: &Canvas, edge: f64) -> Vec<At> {
    let (w, h) = (canvas.w(), canvas.h());
    let c = (std::f64::consts::SQRT_2 - 1.) * 4. / 3.;
    let r = w.min(h / 2.);
    let start = at(edge, 0.);
    let mut out = vec![start];
    cubic(&mut out, start, at(r * c, 0.), at(r, r - r * c), at(r, r));
    let bend = at(r, h - r);
    out.push(bend);
    cubic(&mut out, bend, at(r, h - r + r * c), at(r * c, h), at(edge, h));
    out
}
