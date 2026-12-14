//! The cell a font makes, as every device draws it: as wide as the font's advance, as tall as
//! its ascent and descent with the room between lines, the baseline in the middle of that
//! room, each a whole number of device pixels so the grid doesn't drift.

/// The room between a terminal's lines on every device: its line height over the font's own
/// ascent and descent. A font's leading isn't added.
pub const LINE_HEIGHT: f32 = 1.2;

/// A font's measures at the size a terminal draws it, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub size: f32,
    /// How far a cell's character advances, the font's `M`.
    pub advance: f32,
    pub ascent: f32,
    /// Below the baseline, a positive number.
    pub descent: f32,
}

/// A cell and where text sits in it, in points, each a whole number of device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub cell_width: f32,
    pub cell_height: f32,
    /// From the cell's top to the baseline.
    pub baseline: f32,
    /// From the cell's top to the underline's top.
    pub underline: f32,
    /// How thick an underline or a strike is.
    pub stroke: f32,
}

impl Metrics {
    /// The cell of `font` with lines `line_height` times its ascent and descent apart, at
    /// `scale` device pixels a point.
    pub fn new(font: Font, line_height: f32, scale: f32) -> Metrics {
        let snap = |v: f32| (v * scale).round() / scale;
        let pixel = 1. / scale;
        let text = font.ascent + font.descent;
        let cell_height = snap((text * line_height).max(1.));
        let baseline = snap((cell_height - text) / 2. + font.ascent);
        let stroke = snap((font.size / 14.).max(pixel));
        Metrics {
            cell_width: snap(font.advance).max(pixel),
            cell_height,
            baseline,
            underline: snap(baseline + font.descent / 2.).min(cell_height - stroke),
            stroke,
        }
    }

    /// The cell in the device pixels of `scale`, for its sprites.
    pub fn cell(self, scale: f32) -> crate::Cell {
        crate::Cell::new(
            (self.cell_width * scale).round() as u32,
            (self.cell_height * scale).round() as u32,
        )
    }
}
