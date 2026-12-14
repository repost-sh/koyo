//! Box drawing, U+2500 to U+257F, after Ghostty's `draw/box.zig`: lines from each edge to the
//! middle, light, heavy or double, dashed lines that tile, rounded corners and diagonals.

use crate::canvas::{Canvas, ON};
use crate::geometry::{At, at, cubic};

/// The style of a line from an edge to the middle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Style {
    None,
    Light,
    Heavy,
    Double,
}

/// The line from each edge to the middle: up, right, down, left.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Lines {
    pub up: Style,
    pub right: Style,
    pub down: Style,
    pub left: Style,
}

impl Lines {
    /// Up, right, down and left as digits: 0 none, 1 light, 2 heavy, 3 double.
    pub const fn of(spec: [u8; 4]) -> Lines {
        const fn style(digit: u8) -> Style {
            match digit {
                b'1' => Style::Light,
                b'2' => Style::Heavy,
                b'3' => Style::Double,
                _ => Style::None,
            }
        }
        Lines {
            up: style(spec[0]),
            right: style(spec[1]),
            down: style(spec[2]),
            left: style(spec[3]),
        }
    }
}

/// U+250C to U+254B: corners, tees and crosses, in code order.
const CORNERS: [[u8; 4]; 64] = [
    *b"0110", *b"0210", *b"0120", *b"0220", *b"0011", *b"0012", *b"0021", *b"0022",
    *b"1100", *b"1200", *b"2100", *b"2200", *b"1001", *b"1002", *b"2001", *b"2002",
    *b"1110", *b"1210", *b"2110", *b"1120", *b"2120", *b"2210", *b"1220", *b"2220",
    *b"1011", *b"1012", *b"2011", *b"1021", *b"2021", *b"2012", *b"1022", *b"2022",
    *b"0111", *b"0112", *b"0211", *b"0212", *b"0121", *b"0122", *b"0221", *b"0222",
    *b"1101", *b"1102", *b"1201", *b"1202", *b"2101", *b"2102", *b"2201", *b"2202",
    *b"1111", *b"1112", *b"1211", *b"1212", *b"2111", *b"1121", *b"2121", *b"2112",
    *b"2211", *b"1122", *b"1221", *b"2212", *b"1222", *b"2122", *b"2221", *b"2222",
];

/// U+2550 to U+256C: the double lines.
const DOUBLES: [[u8; 4]; 29] = [
    *b"0303", *b"3030", *b"0310", *b"0130", *b"0330", *b"0013", *b"0031", *b"0033",
    *b"1300", *b"3100", *b"3300", *b"1003", *b"3001", *b"3003", *b"1310", *b"3130",
    *b"3330", *b"1013", *b"3031", *b"3033", *b"0313", *b"0131", *b"0333", *b"1303",
    *b"3101", *b"3303", *b"1313", *b"3131", *b"3333",
];

/// U+2574 to U+257F: half lines.
const HALVES: [[u8; 4]; 12] = [
    *b"0001", *b"1000", *b"0100", *b"0010", *b"0002", *b"2000", *b"0200", *b"0020",
    *b"0201", *b"1020", *b"0102", *b"2010",
];

/// A corner, Ghostty's `Corner`.
#[derive(Clone, Copy)]
pub(crate) enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

pub(crate) fn draw(cp: u32, canvas: &mut Canvas) {
    let light = canvas.thickness;
    let heavy = light * 2;
    match cp {
        0x2500 => lines(canvas, Lines::of(*b"0101")),
        0x2501 => lines(canvas, Lines::of(*b"0202")),
        0x2502 => lines(canvas, Lines::of(*b"1010")),
        0x2503 => lines(canvas, Lines::of(*b"2020")),
        0x2504 => dash_horizontal(canvas, 3, light, light.max(4)),
        0x2505 => dash_horizontal(canvas, 3, heavy, light.max(4)),
        0x2506 => dash_vertical(canvas, 3, light, light.max(4)),
        0x2507 => dash_vertical(canvas, 3, heavy, light.max(4)),
        0x2508 => dash_horizontal(canvas, 4, light, light.max(4)),
        0x2509 => dash_horizontal(canvas, 4, heavy, light.max(4)),
        0x250A => dash_vertical(canvas, 4, light, light.max(4)),
        0x250B => dash_vertical(canvas, 4, heavy, light.max(4)),
        0x250C..=0x254B => lines(canvas, Lines::of(CORNERS[(cp - 0x250C) as usize])),
        0x254C => dash_horizontal(canvas, 2, light, light),
        0x254D => dash_horizontal(canvas, 2, heavy, heavy),
        0x254E => dash_vertical(canvas, 2, light, heavy),
        0x254F => dash_vertical(canvas, 2, heavy, heavy),
        0x2550..=0x256C => lines(canvas, Lines::of(DOUBLES[(cp - 0x2550) as usize])),
        0x256D => arc(canvas, Corner::BottomRight),
        0x256E => arc(canvas, Corner::BottomLeft),
        0x256F => arc(canvas, Corner::TopLeft),
        0x2570 => arc(canvas, Corner::TopRight),
        0x2571 => diagonal_rising(canvas),
        0x2572 => diagonal_falling(canvas),
        0x2573 => {
            diagonal_rising(canvas);
            diagonal_falling(canvas);
        }
        0x2574..=0x257F => lines(canvas, Lines::of(HALVES[(cp - 0x2574) as usize])),
        _ => {}
    }
}

/// Ghostty's `linesChar`: each line from its edge to where it meets the others, so a corner,
/// a tee or a cross joins its neighbours' lines exactly.
#[expect(clippy::too_many_lines, reason = "Ghostty's linesChar, kept as one piece so it reads against its source")]
pub(crate) fn lines(canvas: &mut Canvas, lines: Lines) {
    use Style::{Double, Heavy, Light, None};
    let (w, h) = (canvas.width, canvas.height);
    let light = canvas.thickness;
    let heavy = light * 2;
    let h_light_top = h.saturating_sub(light) / 2;
    let h_light_bottom = h_light_top.saturating_add(light);
    let h_heavy_top = h.saturating_sub(heavy) / 2;
    let h_heavy_bottom = h_heavy_top.saturating_add(heavy);
    let h_double_top = h_light_top.saturating_sub(light);
    let h_double_bottom = h_light_bottom.saturating_add(light);
    let v_light_left = w.saturating_sub(light) / 2;
    let v_light_right = v_light_left.saturating_add(light);
    let v_heavy_left = w.saturating_sub(heavy) / 2;
    let v_heavy_right = v_heavy_left.saturating_add(heavy);
    let v_double_left = v_light_left.saturating_sub(light);
    let v_double_right = v_light_right.saturating_add(light);
    let Lines {
        up,
        right,
        down,
        left,
    } = lines;
    let up_bottom = if left == Heavy || right == Heavy {
        h_heavy_bottom
    } else if left != right || down == up {
        if left == Double || right == Double {
            h_double_bottom
        } else {
            h_light_bottom
        }
    } else if left == None && right == None {
        h_light_bottom
    } else {
        h_light_top
    };
    let down_top = if left == Heavy || right == Heavy {
        h_heavy_top
    } else if left != right || up == down {
        if left == Double || right == Double {
            h_double_top
        } else {
            h_light_top
        }
    } else if left == None && right == None {
        h_light_top
    } else {
        h_light_bottom
    };
    let left_right = if up == Heavy || down == Heavy {
        v_heavy_right
    } else if up != down || left == right {
        if up == Double || down == Double {
            v_double_right
        } else {
            v_light_right
        }
    } else if up == None && down == None {
        v_light_right
    } else {
        v_light_left
    };
    let right_left = if up == Heavy || down == Heavy {
        v_heavy_left
    } else if up != down || right == left {
        if up == Double || down == Double {
            v_double_left
        } else {
            v_light_left
        }
    } else if up == None && down == None {
        v_light_left
    } else {
        v_light_right
    };
    let mut paint = |x0: u32, y0: u32, x1: u32, y1: u32| {
        canvas.rect(x0 as i32, y0 as i32, x1 as i32, y1 as i32, ON);
    };
    match up {
        None => {}
        Light => paint(v_light_left, 0, v_light_right, up_bottom),
        Heavy => paint(v_heavy_left, 0, v_heavy_right, up_bottom),
        Double => {
            let left_bottom = if left == Double { h_light_top } else { up_bottom };
            let right_bottom = if right == Double { h_light_top } else { up_bottom };
            paint(v_double_left, 0, v_light_left, left_bottom);
            paint(v_light_right, 0, v_double_right, right_bottom);
        }
    }
    match right {
        None => {}
        Light => paint(right_left, h_light_top, w, h_light_bottom),
        Heavy => paint(right_left, h_heavy_top, w, h_heavy_bottom),
        Double => {
            let top_left = if up == Double { v_light_right } else { right_left };
            let bottom_left = if down == Double { v_light_right } else { right_left };
            paint(top_left, h_double_top, w, h_light_top);
            paint(bottom_left, h_light_bottom, w, h_double_bottom);
        }
    }
    match down {
        None => {}
        Light => paint(v_light_left, down_top, v_light_right, h),
        Heavy => paint(v_heavy_left, down_top, v_heavy_right, h),
        Double => {
            let left_top = if left == Double { h_light_bottom } else { down_top };
            let right_top = if right == Double { h_light_bottom } else { down_top };
            paint(v_double_left, left_top, v_light_left, h);
            paint(v_light_right, right_top, v_double_right, h);
        }
    }
    match left {
        None => {}
        Light => paint(0, h_light_top, left_right, h_light_bottom),
        Heavy => paint(0, h_heavy_top, left_right, h_heavy_bottom),
        Double => {
            let top_right = if up == Double { v_light_left } else { left_right };
            let bottom_right = if down == Double { v_light_left } else { left_right };
            paint(0, h_double_top, top_right, h_light_top);
            paint(0, h_light_bottom, bottom_right, h_double_bottom);
        }
    }
}

/// How far past the cell's corners a diagonal reaches, keeping its slope.
fn overshoot(canvas: &Canvas) -> (f64, f64) {
    let (w, h) = (canvas.w(), canvas.h());
    (0.5 * (w / h).min(1.), 0.5 * (h / w).min(1.))
}

/// `╱`, from the top right corner to the bottom left, a little past both.
pub(crate) fn diagonal_rising(canvas: &mut Canvas) {
    let (w, h, t) = (canvas.w(), canvas.h(), canvas.t());
    let (sx, sy) = overshoot(canvas);
    canvas.line(at(w + sx, -sy), at(-sx, h + sy), t);
}

/// `╲`, from the top left corner to the bottom right, a little past both.
pub(crate) fn diagonal_falling(canvas: &mut Canvas) {
    let (w, h, t) = (canvas.w(), canvas.h(), canvas.t());
    let (sx, sy) = overshoot(canvas);
    canvas.line(at(-sx, -sy), at(w + sx, h + sy), t);
}

/// A rounded corner, Ghostty's `arc`: straight from the edges, a curve between.
fn arc(canvas: &mut Canvas, corner: Corner) {
    let (width, height, thick) = (canvas.w(), canvas.h(), canvas.t());
    let cx = f64::from(canvas.width.saturating_sub(canvas.thickness) / 2) + thick / 2.;
    let cy = f64::from(canvas.height.saturating_sub(canvas.thickness) / 2) + thick / 2.;
    let radius = width.min(height) / 2.;
    let near = 0.25 * radius;
    let (y_edge, y_dir, x_edge, x_dir) = match corner {
        Corner::TopLeft => (0., -1., 0., -1.),
        Corner::TopRight => (0., -1., width, 1.),
        Corner::BottomLeft => (height, 1., 0., -1.),
        Corner::BottomRight => (height, 1., width, 1.),
    };
    let start = at(cx, cy + y_dir * radius);
    let mut path: Vec<At> = vec![at(cx, y_edge), start];
    cubic(
        &mut path,
        start,
        at(cx, cy + y_dir * near),
        at(cx + x_dir * near, cy),
        at(cx + x_dir * radius, cy),
    );
    path.push(at(x_edge, cy));
    canvas.stroke(&path, thick);
}

/// Ghostty's `dashHorizontal`: `count` dashes `thick` high with half gaps at either end, so
/// a row of them is one even dashed line; a solid line where the cell is too narrow.
fn dash_horizontal(canvas: &mut Canvas, count: u32, thick: u32, gap: u32) {
    let (w, h) = (canvas.width, canvas.height);
    if w < count * 2 {
        lines(canvas, Lines::of(*b"0101"));
        return;
    }
    let gap = gap.min(w / (2 * count)) as i32;
    let dashes = w as i32 - count as i32 * gap;
    let dash = dashes.div_euclid(count as i32);
    let mut extra = dashes.rem_euclid(count as i32);
    let y = (h.saturating_sub(thick) / 2) as i32;
    let mut x = gap.div_euclid(2);
    for _ in 0..count {
        let mut x1 = x + dash;
        if extra > 0 {
            extra -= 1;
            x1 += 1;
        }
        canvas.rect(x, y, x1, y + thick as i32, ON);
        x = x1 + gap;
    }
}

/// Ghostty's `dashVertical`: `count` dashes `thick` wide from the top with a whole gap at the
/// bottom, so a column of them is one even dashed line.
fn dash_vertical(canvas: &mut Canvas, count: u32, thick: u32, gap: u32) {
    let (w, h) = (canvas.width, canvas.height);
    if h < count * 2 {
        lines(canvas, Lines::of(*b"1010"));
        return;
    }
    let gap = gap.min(h / (2 * count)) as i32;
    let dashes = h as i32 - count as i32 * gap;
    let dash = dashes.div_euclid(count as i32);
    let mut extra = dashes.rem_euclid(count as i32);
    let x = (w.saturating_sub(thick) / 2) as i32;
    let mut y = 0;
    for _ in 0..count {
        let mut y1 = y + dash;
        if extra > 0 {
            extra -= 1;
            y1 += 1;
        }
        canvas.rect(x, y, x + thick as i32, y1, ON);
        y = y1 + gap;
    }
}
