//! The plane geometry sprites are made of, in a cell's device pixels with y down: curves
//! flattened to lines, lines stroked with butt caps and mitred joins as Ghostty's canvas
//! strokes them, paths offset, contours clipped to the cell, and a cell less convex shapes.
//! A contour whose signed area is positive is filled; one that runs the other way is a hole.

/// A point in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct At {
    pub x: f64,
    pub y: f64,
}

pub(crate) const fn at(x: f64, y: f64) -> At {
    At { x, y }
}

/// How far a mitre may reach, in stroke widths, before the join is bevelled: cairo's and z2d's.
const MITRE_LIMIT: f64 = 10.;

/// The most a flattened curve strays from the curve, in device pixels.
const TOLERANCE: f64 = 0.05;

fn minus(a: At, b: At) -> At {
    at(a.x - b.x, a.y - b.y)
}

fn plus(a: At, b: At) -> At {
    at(a.x + b.x, a.y + b.y)
}

fn times(a: At, k: f64) -> At {
    at(a.x * k, a.y * k)
}

fn length(a: At) -> f64 {
    a.x.hypot(a.y)
}

/// The unit normal of the segment `a` to `b`, on the side a positive contour's inside is.
fn normal(a: At, b: At) -> Option<At> {
    let d = minus(b, a);
    let len = length(d);
    (len > f64::EPSILON).then(|| at(-d.y / len, d.x / len))
}

/// Twice the signed area of `contour`: positive when it's filled, negative for a hole.
pub(crate) fn area(contour: &[At]) -> f64 {
    let n = contour.len();
    (0..n)
        .map(|i| {
            let (a, b) = (contour[i], contour[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum()
}

/// `contour` turned to run so it's filled (`filled`) or a hole.
pub(crate) fn oriented(mut contour: Vec<At>, filled: bool) -> Vec<At> {
    if (area(&contour) > 0.) != filled {
        contour.reverse();
    }
    contour
}

/// The points after `from` of the cubic Bézier curve through `c1` and `c2` to `to`.
pub(crate) fn cubic(out: &mut Vec<At>, from: At, c1: At, c2: At, to: At) {
    let hull = length(minus(c1, from)) + length(minus(c2, c1)) + length(minus(to, c2));
    let steps = (hull / (8. * TOLERANCE)).sqrt().ceil().clamp(4., 64.) as u32;
    for step in 1..=steps {
        let along = f64::from(step) / f64::from(steps);
        let rest = 1. - along;
        let weights = [
            rest * rest * rest,
            3. * rest * rest * along,
            3. * rest * along * along,
            along * along * along,
        ];
        let mix = |pick: fn(At) -> f64| {
            weights[0] * pick(from) + weights[1] * pick(c1) + weights[2] * pick(c2) + weights[3] * pick(to)
        };
        out.push(at(mix(|p| p.x), mix(|p| p.y)));
    }
}

/// A circle about `center` of `radius`, filled.
pub(crate) fn circle(center: At, radius: f64) -> Vec<At> {
    if radius <= 0. {
        return Vec::new();
    }
    let step = 2. * (1. - TOLERANCE / radius).max(-1.).acos();
    let steps = (std::f64::consts::TAU / step).ceil().clamp(12., 256.) as u32;
    (0..steps)
        .map(|k| {
            let turn = std::f64::consts::TAU * f64::from(k) / f64::from(steps);
            at(center.x + radius * turn.cos(), center.y + radius * turn.sin())
        })
        .collect()
}

/// Where the offset lines of two segments meeting at `p`, with normals `n1` and `n2`, meet
/// `distance` from them, or the two ends of a bevel past the mitre limit.
fn join(out: &mut Vec<At>, p: At, n1: At, n2: At, distance: f64) {
    let dot = n1.x * n2.x + n1.y * n2.y;
    let reach = 1. / f64::midpoint(1., dot).max(0.).sqrt().max(f64::EPSILON);
    if reach > MITRE_LIMIT {
        out.push(plus(p, times(n1, distance)));
        out.push(plus(p, times(n2, distance)));
    } else {
        out.push(plus(p, times(plus(n1, n2), distance / (1. + dot))));
    }
}

/// The normals of an open path's segments, its repeated points dropped.
fn segments(points: &[At]) -> (Vec<At>, Vec<At>) {
    let mut kept: Vec<At> = Vec::with_capacity(points.len());
    for &p in points {
        if kept.last().is_none_or(|&last| length(minus(p, last)) > 1e-9) {
            kept.push(p);
        }
    }
    let normals = kept.windows(2).filter_map(|w| normal(w[0], w[1])).collect();
    (kept, normals)
}

/// The open path `points` moved `distance` along its normals, its joins mitred.
pub(crate) fn offset_open(points: &[At], distance: f64) -> Vec<At> {
    let (kept, normals) = segments(points);
    let (Some(&first), Some(&last)) = (normals.first(), normals.last()) else {
        return Vec::new();
    };
    let mut out = vec![plus(kept[0], times(first, distance))];
    for (i, pair) in normals.windows(2).enumerate() {
        join(&mut out, kept[i + 1], pair[0], pair[1], distance);
    }
    out.push(plus(kept[kept.len() - 1], times(last, distance)));
    out
}

/// The closed contour `points` moved `distance` along its normals, its corners mitred.
pub(crate) fn offset_closed(points: &[At], distance: f64) -> Vec<At> {
    let n = points.len();
    let normals: Vec<Option<At>> = (0..n)
        .map(|i| normal(points[i], points[(i + 1) % n]))
        .collect();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        if let (Some(before), Some(after)) = (normals[(i + n - 1) % n], normals[i]) {
            join(&mut out, points[i], before, after, distance);
        }
    }
    out
}

/// The outline of the open path `points` stroked `width` wide with butt caps.
pub(crate) fn stroke(points: &[At], width: f64) -> Vec<At> {
    let mut outline = offset_open(points, width / 2.);
    let mut other = offset_open(points, -width / 2.);
    other.reverse();
    outline.append(&mut other);
    outline
}

/// `contour` cut to the side of the line `a` to `b` that `keep` says, by Sutherland and
/// Hodgman: inside is where a positive contour's inside is.
fn cut(contour: &[At], from: At, to: At, keep_inside: bool) -> Vec<At> {
    let Some(inward) = normal(from, to) else {
        return contour.to_vec();
    };
    let side = |point: At| {
        let distance = (point.x - from.x) * inward.x + (point.y - from.y) * inward.y;
        if keep_inside { distance } else { -distance }
    };
    let mut out = Vec::with_capacity(contour.len() + 2);
    for i in 0..contour.len() {
        let (here, next) = (contour[i], contour[(i + 1) % contour.len()]);
        let (here_side, next_side) = (side(here), side(next));
        if here_side >= 0. {
            out.push(here);
        }
        if (here_side >= 0.) != (next_side >= 0.) {
            let along = here_side / (here_side - next_side);
            out.push(plus(here, times(minus(next, here), along)));
        }
    }
    out
}

/// `contour` clipped to the rectangle from the origin to `width` by `height`.
pub(crate) fn clip(contour: &[At], width: f64, height: f64) -> Vec<At> {
    let corners = [at(0., 0.), at(width, 0.), at(width, height), at(0., height)];
    let mut out = contour.to_vec();
    for i in 0..4 {
        if out.len() < 3 {
            return Vec::new();
        }
        out = cut(&out, corners[i], corners[(i + 1) % 4], true);
    }
    if out.len() < 3 { Vec::new() } else { out }
}

/// The convex pieces of `pieces`, each convex, less the convex `shape`: what lies outside each
/// of its edges in turn, so the pieces never overlap.
pub(crate) fn subtract(pieces: Vec<Vec<At>>, shape: &[At]) -> Vec<Vec<At>> {
    let shape = oriented(shape.to_vec(), true);
    let mut out = Vec::new();
    for piece in pieces {
        let mut rest = piece;
        for i in 0..shape.len() {
            let (a, b) = (shape[i], shape[(i + 1) % shape.len()]);
            let outside = cut(&rest, a, b, false);
            if outside.len() >= 3 && area(&outside).abs() > 1e-9 {
                out.push(outside);
            }
            rest = cut(&rest, a, b, true);
            if rest.len() < 3 {
                break;
            }
        }
    }
    out
}
