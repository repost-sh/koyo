//! A sprite's shapes as the phone hands them to a renderer (`koyo_phone_sprite` in
//! `include/koyo_phone.h`): the same shapes the Mac draws (`koyo-term-look`), packed so the
//! renderer keeps no table of its own. Every number is little-endian.
//!
//! - `u16` shapes, and each: `u8` kind (0 a rectangle, 1 a path), `u8` alpha of the colour.
//! - A rectangle: `i16` left, top, right and bottom, whole device pixels from the cell's top
//!   left.
//! - A path: `u16` contours, each `u16` points, each `f32` x then y, filled by the nonzero rule.

use koyo_term_look::Shape;

/// `shapes`, packed.
pub fn pack_sprite(shapes: &[Shape]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + shapes.len() * 10);
    out.extend_from_slice(&u16::try_from(shapes.len()).unwrap_or(u16::MAX).to_le_bytes());
    let side = |out: &mut Vec<u8>, value: i32| {
        let clamped = value.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        out.extend_from_slice(&i16::try_from(clamped).unwrap_or_default().to_le_bytes());
    };
    let count = |out: &mut Vec<u8>, len: usize| {
        out.extend_from_slice(&u16::try_from(len).unwrap_or(u16::MAX).to_le_bytes());
    };
    for shape in shapes {
        match shape {
            Shape::Rect {
                left,
                top,
                right,
                bottom,
                alpha,
            } => {
                out.extend_from_slice(&[0, *alpha]);
                for value in [*left, *top, *right, *bottom] {
                    side(&mut out, value);
                }
            }
            Shape::Path { contours, alpha } => {
                out.extend_from_slice(&[1, *alpha]);
                count(&mut out, contours.len());
                for contour in contours {
                    count(&mut out, contour.len());
                    for point in contour {
                        out.extend_from_slice(&point.x.to_le_bytes());
                        out.extend_from_slice(&point.y.to_le_bytes());
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use koyo_term_look::{Cell, draw};

    use super::*;

    #[test]
    fn a_block_packs_to_its_rectangle_and_a_powerline_arrow_to_its_path() {
        let cell = Cell::new(9, 17);
        let full = pack_sprite(&draw('█', cell).unwrap());
        let rect: Vec<u8> = [1u16.to_le_bytes(), [0, 0xff]]
            .concat()
            .into_iter()
            .chain([0i16, 0, 9, 17].iter().flat_map(|v| v.to_le_bytes()))
            .collect();
        assert_eq!(full, rect);
        let arrow = pack_sprite(&draw('\u{E0B0}', cell).unwrap());
        assert_eq!(&arrow[..6], &[1, 0, 1, 0xff, 1, 0]);
        let points = usize::from(u16::from_le_bytes([arrow[6], arrow[7]]));
        assert_eq!(points, 3);
        assert_eq!(arrow.len(), 8 + points * 8);
    }
}
