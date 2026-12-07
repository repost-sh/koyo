//! A code drawn for a phone to scan (`docs/remote.md` 10.1): the modules of its QR code
//! (`koyo_host::remote::modules`) painted as quads, dark on light whatever the theme, inside the
//! quiet zone a reader needs to find it. Each module is whole pixels, so no edge blurs.

use gpui_kit::{Bounds, IntoElement, Styled as _, canvas, fill, point, px, size};

/// The light modules round the code, as the standard asks.
const QUIET_ZONE: usize = 4;

/// `modules`, row by row, `true` where a module is dark, drawn `side` points square at most.
pub(super) fn drawn(modules: Vec<Vec<bool>>, side: f32) -> impl IntoElement {
    let across = modules.len() + 2 * QUIET_ZONE;
    let module = (side / across as f32).floor().max(1.);
    let drawn = module * across as f32;
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let corner = bounds.origin
                + point(
                    ((bounds.size.width - px(drawn)) / 2.).floor(),
                    ((bounds.size.height - px(drawn)) / 2.).floor(),
                );
            let whole = Bounds::new(corner, size(px(drawn), px(drawn)));
            window.paint_quad(fill(whole, gpui_kit::white()));
            for (y, row) in modules.iter().enumerate() {
                for (x, dark) in row.iter().enumerate() {
                    if !dark {
                        continue;
                    }
                    let at = corner
                        + point(
                            px(module * (x + QUIET_ZONE) as f32),
                            px(module * (y + QUIET_ZONE) as f32),
                        );
                    let quad = Bounds::new(at, size(px(module), px(module)));
                    window.paint_quad(fill(quad, gpui_kit::black()));
                }
            }
        },
    )
    .size(px(side))
}
