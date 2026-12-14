//! What a sprite is drawn on: Ghostty's sprite canvas (`src/font/sprite/canvas.zig`) as shapes
//! rather than pixels. Boxes stay whole pixels; filled paths, stroked lines, the canvas
//! inverted, clipped to the cell or mirrored become contours.

use crate::geometry::{self, At, at};
use crate::{Cell, Point, Shape};

/// How much of the colour a shape takes, Ghostty's `Shade`.
pub(crate) const ON: u8 = 0xff;
pub(crate) const DARK: u8 = 0xc0;
pub(crate) const MEDIUM: u8 = 0x80;
pub(crate) const LIGHT: u8 = 0x40;

/// A fraction of a cell's side, Ghostty's `Fraction`: where a fill starts and ends on it.
#[derive(Clone, Copy)]
pub(crate) struct Fraction(pub f64);

impl Fraction {
    pub const ZERO: Fraction = Fraction(0.);
    pub const THIRD: Fraction = Fraction(1. / 3.);
    pub const HALF: Fraction = Fraction(0.5);
    pub const TWO_THIRDS: Fraction = Fraction(2. / 3.);
    pub const FULL: Fraction = Fraction(1.);

    /// The eighths of a side, from none to all of it.
    pub fn eighths(n: u32) -> Fraction {
        Fraction(f64::from(n) / 8.)
    }

    /// Halves likewise.
    pub fn halves(n: u32) -> Fraction {
        Fraction(f64::from(n) / 2.)
    }

    /// Quarters likewise.
    pub fn quarters(n: u32) -> Fraction {
        Fraction(f64::from(n) / 4.)
    }

    /// The fraction as a start on a side `size` long, rounded so it meets the end below it.
    pub fn start(self, size: u32) -> i32 {
        let s = f64::from(size);
        (s - ((1. - self.0) * s).round()) as i32
    }

    /// The fraction as an end on a side `size` long.
    pub fn end(self, size: u32) -> i32 {
        (self.0 * f64::from(size)).round() as i32
    }

    /// The fraction of a side `size` long, unrounded.
    pub fn of(self, size: u32) -> f64 {
        self.0 * f64::from(size)
    }
}

/// A shape drawn so far: a box, or contours with how much of the colour they take.
enum Drawn {
    Box([i32; 4], u8),
    Contours(Vec<Vec<At>>, u8),
}

/// The canvas a sprite is drawn on, the size of its cell.
pub(crate) struct Canvas {
    pub width: u32,
    pub height: u32,
    /// The thickness of a light line, Ghostty's `box_thickness`.
    pub thickness: u32,
    drawn: Vec<Drawn>,
}

impl Canvas {
    pub fn new(cell: Cell) -> Canvas {
        Canvas {
            width: cell.width,
            height: cell.height,
            thickness: cell.thickness,
            drawn: Vec::new(),
        }
    }

    pub fn w(&self) -> f64 {
        f64::from(self.width)
    }

    pub fn h(&self) -> f64 {
        f64::from(self.height)
    }

    pub fn t(&self) -> f64 {
        f64::from(self.thickness)
    }

    /// The shapes drawn, in the order they were.
    pub fn shapes(self) -> Vec<Shape> {
        let point = |p: &At| Point {
            x: p.x as f32,
            y: p.y as f32,
        };
        (self.drawn.into_iter())
            .filter_map(|drawn| match drawn {
                Drawn::Box([left, top, right, bottom], alpha) => {
                    (left < right && top < bottom).then_some(Shape::Rect {
                        left,
                        top,
                        right,
                        bottom,
                        alpha,
                    })
                }
                Drawn::Contours(contours, alpha) => {
                    let contours: Vec<Vec<Point>> = (contours.iter())
                        .filter(|contour| contour.len() >= 3)
                        .map(|contour| contour.iter().map(point).collect())
                        .collect();
                    (!contours.is_empty()).then_some(Shape::Path { contours, alpha })
                }
            })
            .collect()
    }

    /// The pixels between the corners `(x0, y0)` and `(x1, y1)`, Ghostty's `box`.
    pub fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, alpha: u8) {
        let corners = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
        self.drawn.push(Drawn::Box(corners, alpha));
    }

    /// `width` by `height` pixels from `(x, y)`, Ghostty's `rect`.
    pub fn sized(&mut self, x: i32, y: i32, width: i32, height: i32, alpha: u8) {
        self.rect(x, y, x + width, y + height, alpha);
    }

    /// The part of the cell between the fractions, Ghostty's `fill`.
    pub fn fill(&mut self, x0: Fraction, x1: Fraction, y0: Fraction, y1: Fraction) {
        let (w, h) = (self.width, self.height);
        self.rect(x0.start(w), y0.start(h), x1.end(w), y1.end(h), ON);
    }

    /// The polygon through `points`, filled.
    pub fn polygon(&mut self, points: Vec<At>, alpha: u8) {
        let contour = geometry::oriented(points, true);
        self.drawn.push(Drawn::Contours(vec![contour], alpha));
    }

    /// `outer` filled but for `inner`.
    pub fn ring(&mut self, outer: Vec<At>, inner: Vec<At>) {
        let contours = vec![
            geometry::oriented(outer, true),
            geometry::oriented(inner, false),
        ];
        self.drawn.push(Drawn::Contours(contours, ON));
    }

    /// The open path `points` stroked `width` wide with butt caps, Ghostty's `strokePath`.
    pub fn stroke(&mut self, points: &[At], width: f64) {
        let outline = geometry::stroke(points, width);
        if outline.len() >= 3 {
            self.polygon(outline, ON);
        }
    }

    /// The line from `from` to `to`, `width` wide with butt caps, Ghostty's `line`.
    pub fn line(&mut self, from: At, to: At, width: f64) {
        self.stroke(&[from, to], width);
    }

    /// The closed path `points` stroked inside itself `width` wide, Ghostty's
    /// `innerStrokePath` of a closed path.
    pub fn inner_stroke_closed(&mut self, points: Vec<At>, width: f64) {
        let outer = geometry::oriented(points, true);
        let inner = geometry::offset_closed(&outer, width);
        self.ring(outer, inner);
    }

    /// The open path `points` stroked `width` wide on the side `side` of it (1 the side its
    /// normals point to, -1 the other), Ghostty's `innerStrokePath` of an open path.
    pub fn inner_stroke_open(&mut self, points: &[At], width: f64, side: f64) {
        let mut band = points.to_vec();
        let mut offset = geometry::offset_open(points, width * side);
        offset.reverse();
        band.append(&mut offset);
        self.polygon(band, ON);
    }

    /// The cell less what's drawn, which is boxes and convex polygons, Ghostty's `invert`
    /// followed by clipping to the cell.
    pub fn invert(&mut self) {
        let corners = |left: f64, top: f64, right: f64, bottom: f64| {
            vec![at(left, top), at(right, top), at(right, bottom), at(left, bottom)]
        };
        let mut pieces = vec![corners(0., 0., self.w(), self.h())];
        for drawn in std::mem::take(&mut self.drawn) {
            let shapes = match drawn {
                Drawn::Box([left, top, right, bottom], _) => vec![corners(
                    f64::from(left),
                    f64::from(top),
                    f64::from(right),
                    f64::from(bottom),
                )],
                Drawn::Contours(contours, _) => contours,
            };
            for shape in shapes {
                pieces = geometry::subtract(pieces, &shape);
            }
        }
        self.drawn.push(Drawn::Contours(pieces, ON));
    }

    /// Everything drawn clipped to the cell.
    pub fn clip(&mut self) {
        let (w, h) = (self.width as i32, self.height as i32);
        let (fw, fh) = (self.w(), self.h());
        for drawn in &mut self.drawn {
            match drawn {
                Drawn::Box(corners, _) => {
                    *corners = [
                        corners[0].clamp(0, w),
                        corners[1].clamp(0, h),
                        corners[2].clamp(0, w),
                        corners[3].clamp(0, h),
                    ];
                }
                Drawn::Contours(contours, _) => {
                    for contour in contours.iter_mut() {
                        *contour = geometry::clip(contour, fw, fh);
                    }
                }
            }
        }
    }

    /// Everything drawn mirrored left to right about the cell's middle.
    pub fn flip_horizontal(&mut self) {
        let (w, fw) = (self.width as i32, self.w());
        for drawn in &mut self.drawn {
            match drawn {
                Drawn::Box(corners, _) => {
                    *corners = [w - corners[2], corners[1], w - corners[0], corners[3]];
                }
                Drawn::Contours(contours, _) => {
                    for contour in contours.iter_mut() {
                        for p in contour.iter_mut() {
                            p.x = fw - p.x;
                        }
                        contour.reverse();
                    }
                }
            }
        }
    }
}
