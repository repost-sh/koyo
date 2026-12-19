//! Apple's symbols, SF Symbols, as the system draws them: `AppKit` makes each from its name at the
//! point size and weight it's asked for, at the medium scale a symbol takes beside text
//! (`NSImage(systemSymbolName:)` with an `NSImage.SymbolConfiguration`), rasterized at the
//! screen's scale into a mask GPUI keeps in its atlas, and tinted with the colour of the text
//! round it as it's painted (`Window::paint_mask`), as an icon's SVG is. It's laid out at the
//! symbol's own size at that point size, as `AppKit` lays it out. The phone and the Mac's own app
//! name the same symbols (`koyo-swift/KoyoKit/Sources/KoyoKit`), and a control `AppKit` draws
//! takes the same image (`Spec`, `native/glass.rs`).
//!
//! Off macOS there are no system symbols: a symbol takes a square of its point size there, and
//! draws nothing.

use gpui_kit::{
    App, Bounds, IntoElement, ParentElement as _, Pixels, Radians, Refineable as _, RenderOnce,
    StyleRefinement, Styled, TransformationMatrix, Window, canvas, div, px, radians,
};

/// How heavy a symbol is drawn, as the text beside it would be.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
}

/// Which symbol, at what point size and weight: what `AppKit` is asked for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spec {
    pub name: &'static str,
    pub size: f32,
    pub weight: Weight,
}

/// A symbol drawn in the window, in the colour of the text round it unless it's given its own
/// (`text_color`), turned by as much as it's `rotate`d about its middle.
#[derive(IntoElement)]
pub struct Symbol {
    spec: Spec,
    turn: Radians,
    style: StyleRefinement,
}

/// The symbol `name` at `size` points, regular.
pub fn symbol(name: &'static str, size: f32) -> Symbol {
    Symbol {
        spec: Spec {
            name,
            size,
            weight: Weight::Regular,
        },
        turn: radians(0.),
        style: StyleRefinement::default(),
    }
}

impl Symbol {
    /// Drawn as heavy as `weight`.
    pub fn weight(mut self, weight: Weight) -> Self {
        self.spec.weight = weight;
        self
    }

    /// Turned by `turn` about its middle, as it's painted; it's laid out as it is.
    pub fn rotate(mut self, turn: Radians) -> Self {
        self.turn = turn;
        self
    }

    /// What `AppKit` is asked for.
    pub fn spec(&self) -> Spec {
        self.spec
    }
}

impl From<Spec> for Symbol {
    fn from(spec: Spec) -> Self {
        Symbol {
            spec,
            turn: radians(0.),
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for Symbol {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Symbol {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (width, height) = natural(self.spec);
        let (spec, turn) = (self.spec, self.turn);
        let mut frame = div().flex_shrink_0().w(px(width)).h(px(height));
        frame.style().refine(&self.style);
        frame.child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| paint(spec, turn, bounds, window),
            )
            .size_full(),
        )
    }
}

/// The size `spec`'s symbol is laid out at, in points.
#[cfg(target_os = "macos")]
fn natural(spec: Spec) -> (f32, f32) {
    appkit::size(spec).unwrap_or((spec.size, spec.size))
}

#[cfg(not(target_os = "macos"))]
fn natural(spec: Spec) -> (f32, f32) {
    (spec.size, spec.size)
}

/// Paints `spec`'s symbol over `bounds`, turned by `turn`, in the colour of the text it's in.
#[cfg(target_os = "macos")]
fn paint(spec: Spec, turn: Radians, bounds: Bounds<Pixels>, window: &mut Window) {
    let Some(key) = appkit::key(spec) else {
        return;
    };
    let colour = window.text_style().color;
    let scale = window.scale_factor();
    let turned = TransformationMatrix::unit()
        .translate(bounds.center().scale(scale))
        .rotate(turn)
        .translate(bounds.center().scale(-scale));
    let painted = window.paint_mask(bounds, key, turned, colour, |size| {
        Ok(appkit::rasterize(spec, size))
    });
    if let Err(error) = painted {
        log::warn!("couldn't paint the symbol {}: {error:#}", spec.name);
    }
}

#[cfg(not(target_os = "macos"))]
fn paint(_: Spec, _: Radians, _: Bounds<Pixels>, _: &mut Window) {}

#[cfg(target_os = "macos")]
pub use appkit::image;

#[cfg(target_os = "macos")]
mod appkit {
    //! The symbols `AppKit` made, kept for as long as the app runs: each asked for once, by its
    //! name, size and weight, on the main thread, where the views it's drawn in are.

    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::ffi::c_void;

    use gpui_kit::{DevicePixels, SharedString, Size};
    use objc2::rc::Retained;
    use objc2_app_kit::{
        NSFontWeight, NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold,
        NSGraphicsContext, NSImage, NSImageSymbolConfiguration, NSImageSymbolScale,
    };
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGColorSpace, CGImageAlphaInfo, kCGColorSpaceSRGB,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    use super::{Spec, Weight};

    /// A symbol `AppKit` made: its image, the size it's laid out at, and what GPUI's atlas
    /// knows its masks by.
    struct Made {
        image: Retained<NSImage>,
        size: (f32, f32),
        key: SharedString,
    }

    /// What a symbol is kept by: its name, its size's bits and its weight.
    type Asked = (&'static str, u32, Weight);

    thread_local! {
        /// Each symbol asked for, or none where `AppKit` has no symbol by its name.
        static MADE: RefCell<HashMap<Asked, Option<Made>>> = RefCell::new(HashMap::new());
    }

    /// What `made` says of `spec`'s symbol, made the first time it's asked for.
    fn with_made<R>(spec: Spec, said: impl FnOnce(&Made) -> R) -> Option<R> {
        MADE.with(|made| {
            let mut made = made.borrow_mut();
            let asked = (spec.name, spec.size.to_bits(), spec.weight);
            made.entry(asked).or_insert_with(|| make(spec)).as_ref().map(said)
        })
    }

    /// `spec`'s symbol, as `AppKit` makes it; none, logged, where it has none by that name.
    fn make(spec: Spec) -> Option<Made> {
        let name = NSString::from_str(spec.name);
        let Some(symbol) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&name, None)
        else {
            log::warn!("AppKit has no symbol called {}", spec.name);
            return None;
        };
        let configuration = NSImageSymbolConfiguration::configurationWithPointSize_weight_scale(
            f64::from(spec.size),
            weight(spec.weight),
            NSImageSymbolScale::Medium,
        );
        let image = symbol.imageWithSymbolConfiguration(&configuration)?;
        let size = image.size();
        Some(Made {
            image,
            size: (size.width as f32, size.height as f32),
            key: format!("sf-symbol:{}:{}:{:?}", spec.name, spec.size, spec.weight).into(),
        })
    }

    /// `AppKit`'s font weight for `weight`.
    fn weight(weight: Weight) -> NSFontWeight {
        // SAFETY: constants `AppKit` defines, read as they are.
        unsafe {
            match weight {
                Weight::Regular => NSFontWeightRegular,
                Weight::Medium => NSFontWeightMedium,
                Weight::Semibold => NSFontWeightSemibold,
            }
        }
    }

    /// The size `spec`'s symbol is laid out at, in points.
    pub(super) fn size(spec: Spec) -> Option<(f32, f32)> {
        with_made(spec, |made| made.size)
    }

    /// What GPUI's atlas knows `spec`'s masks by.
    pub(super) fn key(spec: Spec) -> Option<SharedString> {
        with_made(spec, |made| made.key.clone())
    }

    /// `spec`'s symbol as `AppKit` makes it, for a control it draws.
    pub fn image(spec: Spec) -> Option<Retained<NSImage>> {
        with_made(spec, |made| made.image.clone())
    }

    /// `spec`'s symbol drawn over `size` device pixels, as how much of each pixel it covers, a
    /// byte a pixel, its top row first: drawn by `AppKit` as a template image is, in black, into a
    /// bitmap of four bytes a pixel, of which its alpha is the coverage. `AppKit` draws no symbol
    /// into a bitmap of alpha alone.
    pub(super) fn rasterize(spec: Spec, size: Size<DevicePixels>) -> Option<Vec<u8>> {
        let width = usize::try_from(size.width.0).ok()?;
        let height = usize::try_from(size.height.0).ok()?;
        let image = image(spec)?;
        let mut pixels = vec![0u8; width * height * 4];
        // SAFETY: a constant Quartz defines.
        let srgb = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
        // SAFETY: `pixels` is `width * 4` bytes a row for `height` rows, and outlives the
        // context, dropped before the pixels are read.
        let bitmap = unsafe {
            CGBitmapContextCreate(
                pixels.as_mut_ptr().cast::<c_void>(),
                width,
                height,
                8,
                width * 4,
                Some(&srgb),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        }?;
        let context = NSGraphicsContext::graphicsContextWithCGContext_flipped(&bitmap, false);
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        let all = NSRect::new(NSPoint::new(0., 0.), NSSize::new(width as f64, height as f64));
        image.drawInRect(all);
        NSGraphicsContext::restoreGraphicsState_class();
        drop(context);
        drop(bitmap);
        Some(pixels.as_chunks::<4>().0.iter().map(|pixel| pixel[3]).collect())
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use gpui_kit::{DevicePixels, size};

    use super::{Spec, Weight, appkit};

    /// `AppKit` makes a symbol it names at the size it's asked for, and draws it as coverage, a
    /// byte a pixel, some of it covered and some not; a name it doesn't know makes nothing.
    #[test]
    fn appkit_draws_a_symbol_it_names_and_nothing_for_one_it_doesnt() {
        let gear = Spec {
            name: "gearshape",
            size: 17.,
            weight: Weight::Regular,
        };
        let (width, height) = appkit::size(gear).expect("AppKit has the gear");
        assert!(width >= 17. && height >= 17., "{width} by {height}");
        let device = size(DevicePixels::from(42), DevicePixels::from(42));
        let drawn = appkit::rasterize(gear, device).expect("it's drawn");
        assert_eq!(drawn.len(), 42 * 42);
        assert!(drawn.contains(&255), "some of it is covered");
        assert!(drawn.contains(&0), "some of it isn't");
        let heavier = appkit::rasterize(Spec { weight: Weight::Semibold, ..gear }, device);
        assert_ne!(heavier.as_ref(), Some(&drawn), "a heavier gear is drawn heavier");
        let unknown = Spec {
            name: "no.such.symbol",
            ..gear
        };
        assert_eq!(appkit::size(unknown), None);
        assert_eq!(appkit::rasterize(unknown, device), None);
    }
}
