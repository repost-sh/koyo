//! Text cut to fit its room, as Koyo cuts it everywhere: where the room ends, with no mark after
//! it. gpui's `truncate` and `text_ellipsis` draw an ellipsis there, which Koyo writes nowhere a
//! person reads, so Clippy's `disallowed-methods` sends them here.

use gpui_kit::{SharedString, Styled, TextOverflow};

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
