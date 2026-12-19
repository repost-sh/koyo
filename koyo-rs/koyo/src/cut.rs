//! Text cut to fit its room, as Koyo cuts it everywhere: where the room ends, with no mark after
//! it. gpui's `truncate` and `text_ellipsis` draw an ellipsis there, which Koyo writes nowhere a
//! person reads, so Clippy's `disallowed-methods` sends them here.

use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Display, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Overflow, ParentElement as _, Pixels, SharedString,
    Style, Styled, TextOverflow, Window, div, px,
};

/// How far in from where the room ends text that runs past it fades out, as the phone's titles
/// fade.
pub const FADE: f32 = 23.;

/// What cuts the text it holds to fit its room, on one line.
pub trait Cut: Styled + Sized {
    /// The text cut at its end.
    fn cut(self) -> Self {
        (self.overflow_hidden().whitespace_nowrap())
            .text_overflow(TextOverflow::Truncate(SharedString::default()))
    }

    /// The text cut at its start, for a path whose end says the most.
    fn cut_start(self) -> Self {
        (self.overflow_hidden().whitespace_nowrap())
            .text_overflow(TextOverflow::TruncateStart(SharedString::default()))
    }
}

impl<T: Styled> Cut for T {}

/// `text` on one line, fading out where its room ends when it runs past it, and whole when it
/// fits.
pub fn faded(text: impl IntoElement) -> Faded {
    Faded {
        text: div().flex_none().whitespace_nowrap().child(text).into_any_element(),
    }
}

pub struct Faded {
    text: AnyElement,
}

impl Element for Faded {
    type RequestLayoutState = LayoutId;
    type PrepaintState = Pixels;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let text = self.text.request_layout(window, cx);
        let mut style = Style {
            display: Display::Flex,
            ..Style::default()
        };
        style.overflow.x = Overflow::Hidden;
        style.min_size.width = px(0.).into();
        (window.request_layout(style, [text], cx), text)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        text: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) -> Pixels {
        self.text.prepaint(window, cx);
        let runs_past = window.layout_bounds(*text).size.width > bounds.size.width;
        if runs_past { px(FADE) } else { Pixels::ZERO }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut LayoutId,
        fade: &mut Pixels,
        window: &mut Window,
        cx: &mut App,
    ) {
        let fade = *fade;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.with_trailing_fade(bounds, fade, |window| self.text.paint(window, cx));
        });
    }
}
