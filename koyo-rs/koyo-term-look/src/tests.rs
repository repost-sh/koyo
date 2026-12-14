use super::*;

/// The cells the tests draw in: even and odd sides, thin and thick lines, a phone's and a
/// Mac's sizes, and the smallest a pinned grid gets.
const CELLS: [(u32, u32); 10] = [
    (18, 36),
    (12, 24),
    (11, 21),
    (9, 17),
    (8, 16),
    (16, 39),
    (23, 54),
    (7, 15),
    (5, 9),
    (3, 6),
];

fn cells() -> impl Iterator<Item = Cell> {
    CELLS.iter().map(|&(width, height)| Cell::new(width, height))
}

fn every_sprite() -> impl Iterator<Item = char> {
    RANGES.iter().flat_map(|&(first, last)| first..=last)
}

/// The winding of `contours` round `(x, y)`.
fn winding(contours: &[Vec<Point>], x: f32, y: f32) -> i32 {
    let mut winding = 0;
    for contour in contours {
        for (i, a) in contour.iter().enumerate() {
            let b = contour[(i + 1) % contour.len()];
            let side = (b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y);
            if a.y <= y && b.y > y && side > 0. {
                winding += 1;
            } else if a.y > y && b.y <= y && side < 0. {
                winding -= 1;
            }
        }
    }
    winding
}

/// Whether the pixel at column `x`, row `y` is drawn, sampled at its centre.
fn drawn(shapes: &[Shape], x: i32, y: i32) -> bool {
    shapes.iter().any(|shape| match shape {
        Shape::Rect {
            left,
            top,
            right,
            bottom,
            ..
        } => (*left..*right).contains(&x) && (*top..*bottom).contains(&y),
        Shape::Path { contours, .. } => winding(contours, x as f32 + 0.5, y as f32 + 0.5) != 0,
    })
}

fn sprite(c: char, cell: Cell) -> Vec<Shape> {
    draw(c, cell).unwrap_or_else(|| panic!("U+{:04X} isn't drawn", u32::from(c)))
}

/// The rows a sprite draws in column `x`, or the columns it draws in row `y`.
fn column(shapes: &[Shape], x: i32, cell: Cell) -> Vec<i32> {
    (0..cell.height as i32).filter(|&y| drawn(shapes, x, y)).collect()
}

fn row(shapes: &[Shape], y: i32, cell: Cell) -> Vec<i32> {
    (0..cell.width as i32).filter(|&x| drawn(shapes, x, y)).collect()
}

#[test]
fn every_character_in_the_ranges_is_drawn_within_reach_of_its_cell() {
    for cell in cells() {
        let (w, h) = (cell.width as f32, cell.height as f32);
        let (reach_x, reach_y) = (w / 4., h / 4.);
        for c in every_sprite() {
            let shapes = sprite(c, cell);
            if c == '\u{1FB93}' {
                assert!(shapes.is_empty(), "U+1FB93 is a hole in Unicode, drawn empty");
                continue;
            }
            let roomy = cell.width >= 9 && cell.height >= 17;
            assert!(!roomy || !shapes.is_empty(), "U+{:04X} draws nothing in {cell:?}", u32::from(c));
            let inside = |x: f32, y: f32| {
                (-reach_x..=w + reach_x).contains(&x) && (-reach_y..=h + reach_y).contains(&y)
            };
            for shape in &shapes {
                let fits = match shape {
                    Shape::Rect {
                        left,
                        top,
                        right,
                        bottom,
                        ..
                    } => inside(*left as f32, *top as f32) && inside(*right as f32, *bottom as f32),
                    Shape::Path { contours, .. } => {
                        contours.iter().flatten().all(|p| inside(p.x, p.y))
                    }
                };
                assert!(fits, "U+{:04X} reaches too far out of {cell:?}", u32::from(c));
            }
        }
    }
}

#[test]
fn the_characters_round_the_ranges_are_the_fonts() {
    for c in ['a', '字', '\u{24FF}', '\u{25A0}', '\u{25E1}', '\u{E0AF}', '\u{E0C0}', '\u{1FBB0}', '\u{1FBF0}', '\u{1CC1A}', '\u{1CEB0}'] {
        assert_eq!(draw(c, Cell::new(9, 17)), None, "U+{:04X}", u32::from(c));
    }
}

/// The arms of a box-drawing character that reach the right edge and the bottom edge, and
/// the left and top edges, by style: what must meet a neighbour's.
fn reaches(c: char) -> Option<[u8; 4]> {
    let spec = |s: &[u8; 4]| Some(s.map(|d| d - b'0'));
    match c {
        '─' => spec(b"0101"),
        '━' => spec(b"0202"),
        '│' => spec(b"1010"),
        '┃' => spec(b"2020"),
        '┌' | '╭' => spec(b"0110"),
        '┐' | '╮' => spec(b"0011"),
        '└' | '╰' => spec(b"1100"),
        '┘' | '╯' => spec(b"1001"),
        '├' => spec(b"1110"),
        '┤' => spec(b"1011"),
        '┬' => spec(b"0111"),
        '┴' => spec(b"1101"),
        '┼' => spec(b"1111"),
        '┏' => spec(b"0220"),
        '┓' => spec(b"0022"),
        '┗' => spec(b"2200"),
        '┛' => spec(b"2002"),
        '┣' => spec(b"2220"),
        '┫' => spec(b"2022"),
        '┳' => spec(b"0222"),
        '┻' => spec(b"2202"),
        '╋' => spec(b"2222"),
        '┝' => spec(b"1210"),
        '┥' => spec(b"1012"),
        '┰' => spec(b"0121"),
        '┸' => spec(b"2101"),
        '═' => spec(b"0303"),
        '║' => spec(b"3030"),
        '╔' => spec(b"0330"),
        '╗' => spec(b"0033"),
        '╚' => spec(b"3300"),
        '╝' => spec(b"3003"),
        '╠' => spec(b"3330"),
        '╣' => spec(b"3033"),
        '╦' => spec(b"0333"),
        '╩' => spec(b"3303"),
        '╬' => spec(b"3333"),
        '╞' => spec(b"1310"),
        '╡' => spec(b"1013"),
        '╥' => spec(b"0131"),
        '╨' => spec(b"3101"),
        '╴' => spec(b"0001"),
        '╶' => spec(b"0100"),
        '╵' => spec(b"1000"),
        '╷' => spec(b"0010"),
        _ => None,
    }
}

/// Every pair of box-drawing characters whose arms meet draws them in the same pixels at the
/// edge, in any cell wide enough to keep a heavy or double line off its sides.
#[test]
fn lines_join_across_cells() {
    let chars: Vec<char> = ('\u{2500}'..='\u{257F}').filter(|&c| reaches(c).is_some()).collect();
    for cell in cells().filter(|cell| cell.width >= 5) {
        let (right, bottom) = (cell.width as i32 - 1, cell.height as i32 - 1);
        for &a in &chars {
            let [_, a_right, a_down, _] = reaches(a).unwrap_or_default();
            let left_of = sprite(a, cell);
            for &b in &chars {
                let [b_up, _, _, b_left] = reaches(b).unwrap_or_default();
                let right_of = sprite(b, cell);
                if a_right != 0 && a_right == b_left {
                    assert_eq!(
                        column(&left_of, right, cell),
                        column(&right_of, 0, cell),
                        "{a}{b} don't meet across in {cell:?}"
                    );
                }
                if a_down != 0 && a_down == b_up {
                    assert_eq!(
                        row(&left_of, bottom, cell),
                        row(&right_of, 0, cell),
                        "{a} over {b} don't meet in {cell:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn dashed_lines_run_on_from_cell_to_cell() {
    for cell in cells() {
        let solid = sprite('─', cell);
        let rows = column(&solid, 0, cell);
        for dashed in ['┄', '┈', '╌'] {
            let shapes = sprite(dashed, cell);
            let drawn_rows: Vec<i32> = (0..cell.height as i32)
                .filter(|&y| (0..cell.width as i32).any(|x| drawn(&shapes, x, y)))
                .collect();
            assert_eq!(drawn_rows, rows, "{dashed} sits off the line in {cell:?}");
        }
    }
}

/// Characters whose union fills their cell, each whole pixels inside it.
const TILINGS: [&[char]; 6] = [
    &['█'],
    &['▀', '▄'],
    &['▌', '▐'],
    &['▘', '▝', '▖', '▗'],
    &['🬀', '🬁', '🬃', '🬇', '🬏', '🬞'],
    &['\u{1FB82}', '\u{2586}'],
];

#[test]
fn blocks_tile_without_a_seam_at_any_scale() {
    for width in 1..=40 {
        for height in (1..=90).step_by(1) {
            let cell = Cell::new(width, height);
            for tiling in TILINGS {
                let shapes: Vec<Shape> = tiling.iter().flat_map(|&c| sprite(c, cell)).collect();
                for shape in &shapes {
                    let Shape::Rect {
                        left,
                        top,
                        right,
                        bottom,
                        ..
                    } = *shape
                    else {
                        panic!("{tiling:?} isn't drawn in whole pixels");
                    };
                    assert!(
                        left >= 0 && top >= 0 && right <= width as i32 && bottom <= height as i32,
                        "{tiling:?} leaves {cell:?}"
                    );
                }
                for y in 0..height as i32 {
                    for x in 0..width as i32 {
                        assert!(drawn(&shapes, x, y), "{tiling:?} leaves ({x}, {y}) of {cell:?} bare");
                    }
                }
            }
        }
    }
}

#[test]
fn the_shades_fill_the_whole_cell_lighter() {
    let cell = Cell::new(9, 17);
    let alphas: Vec<u8> = ['░', '▒', '▓', '█']
        .iter()
        .map(|&c| match sprite(c, cell).as_slice() {
            [Shape::Rect { left: 0, top: 0, right: 9, bottom: 17, alpha }] => *alpha,
            other => panic!("{c} is drawn as {other:?}"),
        })
        .collect();
    assert_eq!(alphas, [0x40, 0x80, 0xc0, 0xff]);
}

/// An arrow covers the edge it meets but for the two corner pixels, which it cuts.
#[test]
fn powerline_arrows_fill_the_edge_they_meet() {
    for cell in cells() {
        let full: Vec<i32> = (1..cell.height as i32 - 1).collect();
        let edge = |shapes: &[Shape], x: i32| -> Vec<i32> {
            column(shapes, x, cell).into_iter().filter(|y| full.contains(y)).collect()
        };
        assert_eq!(edge(&sprite('\u{E0B0}', cell), 0), full, "{cell:?}");
        let last = cell.width as i32 - 1;
        assert_eq!(edge(&sprite('\u{E0B2}', cell), last), full, "{cell:?}");
    }
}

#[test]
fn a_cell_is_its_lines_room_and_whole_pixels() {
    let font = Font {
        size: 13.,
        advance: 7.825_195,
        ascent: 12.377_93,
        descent: 3.133_789,
    };
    for scale in [1., 2., 3.] {
        let metrics = Metrics::new(font, LINE_HEIGHT, scale);
        let whole = |v: f32| ((v * scale).round() - v * scale).abs() < 1e-3;
        assert!(whole(metrics.cell_width) && whole(metrics.cell_height) && whole(metrics.baseline));
        let room = (font.ascent + font.descent) * LINE_HEIGHT;
        assert!((metrics.cell_height - room).abs() <= 0.5 / scale, "{metrics:?} at {scale}");
        let above = metrics.baseline - font.ascent;
        let below = metrics.cell_height - metrics.baseline - font.descent;
        assert!((above - below).abs() <= 1. / scale, "the baseline is off centre: {metrics:?}");
        assert!(metrics.underline + metrics.stroke <= metrics.cell_height);
    }
    assert_eq!(Metrics::new(font, LINE_HEIGHT, 2.).cell(2.), Cell::new(16, 37));
}
