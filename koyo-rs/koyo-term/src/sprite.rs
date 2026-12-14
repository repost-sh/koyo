//! Box drawing, block elements, Legacy Computing's and Powerline's glyphs drawn from their
//! shapes in device pixels (`koyo-term-look`, after Ghostty's sprite font), never from the
//! font, so lines join across cells and blocks tile without seams (`docs/terminals.md` 7.2).
//! The phone's renderer draws the same shapes.

use std::rc::Rc;

use gpui_kit::{
    Bounds, FillOptions, Hsla, PathBuilder, PathStyle, Pixels, Window, fill, point, px, size,
};
use koyo_term_look::{Cell, Shape};

/// Paints `shapes`, a sprite's in a cell whose top left is `origin`, in `color`.
pub fn paint(shapes: &Rc<[Shape]>, origin: gpui_kit::Point<Pixels>, color: Hsla, window: &mut Window) {
    let scale = window.scale_factor();
    let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
    let (left, top) = (snap(origin.x), snap(origin.y));
    let at = |x: f32, y: f32| point(left + px(x / scale), top + px(y / scale));
    for shape in shapes.iter() {
        match shape {
            Shape::Rect {
                left: x0,
                top: y0,
                right: x1,
                bottom: y1,
                alpha,
            } => {
                let corner = at(*x0 as f32, *y0 as f32);
                let extent = size(px((x1 - x0) as f32 / scale), px((y1 - y0) as f32 / scale));
                let shade = color.opacity(f32::from(*alpha) / 255.);
                window.paint_quad(fill(Bounds::new(corner, extent), shade));
            }
            Shape::Path { contours, alpha } => {
                let style = PathStyle::Fill(FillOptions::non_zero());
                let mut path = PathBuilder::fill().with_style(style);
                for contour in contours {
                    let mut points = contour.iter().map(|p| at(p.x, p.y));
                    let Some(first) = points.next() else { continue };
                    path.move_to(first);
                    for next in points {
                        path.line_to(next);
                    }
                    path.close();
                }
                match path.build() {
                    Ok(built) => window.paint_path(built, color.opacity(f32::from(*alpha) / 255.)),
                    Err(error) => log::debug!("couldn't build a sprite's path: {error}"),
                }
            }
        }
    }
}

/// The device-pixel cell a sprite is drawn in: `area`'s, its lines as thick as a single cell
/// `cell_width` wide draws them.
pub fn cell(area: Bounds<Pixels>, cell_width: Pixels, scale: f32) -> Cell {
    let device = |v: Pixels| (f32::from(v) * scale).round() as u32;
    Cell {
        width: device(area.size.width),
        height: device(area.size.height),
        thickness: Cell::new(device(cell_width), device(area.size.height)).thickness,
    }
}
