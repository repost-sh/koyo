//! What the renderer draws of a frosted card's blur (`set_surface_blur`): what's under it
//! softened, as far as its rounded shape, and the rest of the frame as it was drawn.

use gpui_apple::metal_renderer::{Blur, Context, MetalRenderer, set_surface_blur};
use gpui_kit::{
    Bounds, ContentMask, DevicePixels, Hsla, PaintSurface, Quad, ScaledPixels, Scene, point, size,
};

use crate::surfaces::marker;

fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
    Bounds::new(
        point(ScaledPixels(x), ScaledPixels(y)),
        size(ScaledPixels(width), ScaledPixels(height)),
    )
}

/// A frame 64 by 32 drawn in `columns`, each where it starts, how wide it is and how light,
/// with a surface over `over` blurring as `blur` says; the red of each pixel.
fn drawn(
    columns: &[(f32, f32, f32)],
    over: Bounds<ScaledPixels>,
    blur: Blur,
) -> impl Fn(u32, u32) -> u8 {
    let frame = bounds(0., 0., 64., 32.);
    let mut scene = Scene::default();
    for &(x, width, l) in columns {
        scene.insert_primitive(Quad {
            order: 0,
            bounds: bounds(x, 0., width, 32.),
            content_mask: ContentMask { bounds: frame },
            background: Hsla {
                h: 0.,
                s: 0.,
                l,
                a: 1.,
            }
            .into(),
            ..Quad::default()
        });
    }
    let buffer = marker().unwrap();
    set_surface_blur(&buffer, blur);
    scene.insert_primitive(PaintSurface {
        order: 1,
        bounds: over,
        content_mask: ContentMask { bounds: frame },
        image_buffer: buffer,
    });
    scene.finish();
    let mut renderer = MetalRenderer::new_headless(Context::default()).unwrap();
    let image = renderer
        .render_scene_to_image(&scene, size(DevicePixels(64), DevicePixels(32)))
        .unwrap();
    move |x, y| image.get_pixel(x, y).0[0]
}

#[test]
fn a_blurring_surface_softens_what_is_under_it_and_leaves_the_rest_of_the_frame_sharp() {
    let halves = [(0., 32., 1.), (32., 32., 0.)];
    let blur = Blur {
        radius: 4.,
        corner: 0.,
    };
    let red = drawn(&halves, bounds(16., 0., 32., 16.), blur);
    for x in [31, 32] {
        assert!(
            (60..200).contains(&red(x, 8)),
            "under it, the edge is grey: {}",
            red(x, 8)
        );
    }
    assert_eq!(
        (red(31, 24), red(32, 24)),
        (255, 0),
        "beside it, the edge is sharp"
    );
    assert!(
        red(17, 8) > 240,
        "under it, far from the edge, white: {}",
        red(17, 8)
    );
    assert!(
        red(46, 8) < 15,
        "under it, far from the edge, black: {}",
        red(46, 8)
    );
}

#[test]
fn a_blurring_surface_leaves_the_frame_sharp_outside_its_rounded_corners() {
    let stripes: Vec<_> = (0..64u8)
        .map(|x| (f32::from(x), 1., f32::from(x % 2)))
        .collect();
    let blur = Blur {
        radius: 3.,
        corner: 8.,
    };
    let red = drawn(&stripes, bounds(16., 8., 32., 16.), blur);
    assert!(
        (90..170).contains(&red(32, 16)),
        "inside, the stripes are grey: {}",
        red(32, 16)
    );
    for (x, y) in [(16, 8), (47, 8), (47, 23), (16, 23)] {
        assert!(
            matches!(red(x, y), 0 | 255),
            "its corner ({x}, {y}) as drawn: {}",
            red(x, y)
        );
    }
}
