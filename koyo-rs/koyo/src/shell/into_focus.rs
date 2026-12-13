//! A tab coming into focus (`docs/layout.md`, Coming into focus): as the window shows a tab in
//! another's place, a chat, a terminal, a file, the changes, a split or the Settings tab, what it
//! draws of it is blurred at first, by the settings' `focus_blur_pt`, and comes sharp over their
//! `focus_fade_ms`, easing out as a page coming back does (`browser/stand_in.rs`,
//! `theme::into_focus`).
//!
//! The blur is the renderer's, as a frosted card's is (`theme::frosted`): a buffer marked to blur
//! (`set_surface_blur`), painted over all the tab is drawn in right after the tab and before what
//! floats over it, has what the frame holds under it drawn there blurred. Each window has one
//! such buffer, marked anew at each frame of the fade with how far it blurs then, and frames are
//! asked for only while it runs. A page is drawn by its engine in a view over the window's
//! drawing, where the blur can't reach, and brings its own picture: a tab of pages alone has
//! nothing of the window's to bring into focus, and asks for no frames.
//!
//! The fade is a view of its own over the tab's place ([`IntoFocus`]), so each of its frames
//! builds it alone and not the shell around it. The shell tells it what's shown as it follows the
//! shared state, and it's drawn anew only when that changed: the window's first frame notes what
//! it shows without a fade, and so does the first frame that shows a tab after frames that showed
//! none, as the window opens and its projects load.

use std::time::{Duration, Instant};

use gpui_kit::{
    App, Bounds, Context, Div, Entity, IntoElement, ParentElement as _, Pixels, Render,
    StyleRefinement, Styled as _, Window, canvas,
};
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

use super::Shared;
use crate::model::Win;
use crate::surfaces::marker;
use crate::theme::{self, into_focus};

/// What's shown where a tab goes, told apart from what was shown before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    /// The Settings tab.
    Settings,
    /// A tab, by its first pane as its picture is (`pictures.rs`), and whether the window draws
    /// any of it: not if it's pages alone.
    Tab { key: u64, drawn: bool },
}

impl Shown {
    /// Whether the window draws any of it, which can come into focus.
    fn drawn(self) -> bool {
        match self {
            Shown::Settings => true,
            Shown::Tab { drawn, .. } => drawn,
        }
    }
}

impl Shared {
    /// What's shown where a tab goes: the Settings tab while it's in front, else the tab shown;
    /// none while there's no tab to show.
    pub(super) fn shown_in_place(&self, by: Win) -> Option<Shown> {
        if self.workspace.settings_shown(by).is_some() {
            return Some(Shown::Settings);
        }
        let tab = self.workspace.tab_shown(by)?;
        let drawn = tab.any_pane(&|pane| pane.view().is_none());
        Some(Shown::Tab { key: tab.first().id, drawn })
    }
}

/// What a window showed where a tab goes, and its coming into focus while it lasts.
struct Focusing {
    /// What the last frame that showed something there showed.
    shown: Option<Shown>,
    /// When what's shown began coming into focus, while it is.
    began: Option<Instant>,
    /// The buffer that stands for the blur, marked anew at each frame with how far it blurs.
    blur: Option<CFRetained<CVPixelBuffer>>,
}

impl Focusing {
    /// The window draws `shown` where a tab goes for the first time.
    fn new(shown: Option<Shown>) -> Self {
        Focusing {
            shown,
            began: None,
            blur: None,
        }
    }

    /// A frame draws `shown` where a tab goes at `now`: what the window draws begins coming into
    /// focus if it's in the place of something else shown there, and what it doesn't draw ends
    /// any coming into focus of what was shown before it.
    fn note(&mut self, shown: Option<Shown>, now: Instant) {
        let Some(shown) = shown else {
            return;
        };
        if self.shown.replace(shown).is_some_and(|before| before != shown) {
            self.began = shown.drawn().then_some(now);
        }
    }

    /// How much of the blur is left at `now`, over `length`: none once it's sharp, which ends
    /// the coming into focus.
    fn left(&mut self, now: Instant, length: Duration) -> f32 {
        let since = |began: Instant| now.saturating_duration_since(began);
        let left = (self.began).map_or(0., |began| into_focus::left_after(since(began), length));
        if left <= 0. {
            self.began = None;
        }
        left
    }

    /// The buffer that stands for the blur, made the first time it's asked for; none where
    /// there can't be one.
    fn buffer(&mut self) -> Option<CFRetained<CVPixelBuffer>> {
        if self.blur.is_none() {
            self.blur = marker();
        }
        self.blur.clone()
    }
}

/// The buffer that stands for the blur, and how much of the blur is left this frame.
type Blurring = (CFRetained<CVPixelBuffer>, f32);

/// What's drawn where a tab goes coming into focus as it takes the place of something else: a
/// view of its own, laid over all that's drawn there, so each frame of the fade builds it alone.
#[derive(Default)]
pub(super) struct IntoFocus {
    /// What the window shows there, and how long what's shown takes to come into focus, as the
    /// shell last said.
    shown: Option<Shown>,
    length: Duration,
    /// What it showed and how far it's come into focus, from the first time it's built.
    focusing: Option<Focusing>,
}

impl IntoFocus {
    /// The window shows `shown` where a tab goes from now on, which takes `length` to come into
    /// focus: drawn anew, to note it, if that's news.
    pub(super) fn show(
        &mut self,
        (shown, length): (Option<Shown>, Duration),
        cx: &mut Context<Self>,
    ) {
        if (self.shown, self.length) != (shown, length) {
            (self.shown, self.length) = (shown, length);
            cx.notify();
        }
    }
}

impl Render for IntoFocus {
    /// Notes what the window shows where a tab goes, and blurs over it as far as is left of its
    /// coming into focus, asking for another frame while there is.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (shown, length) = (self.shown, self.length);
        let now = cx.background_executor().now();
        let focusing = self.focusing.get_or_insert_with(|| Focusing::new(shown));
        focusing.note(shown, now);
        let left = focusing.left(now, length);
        let blurring = (left > 0.)
            .then(|| focusing.buffer().map(|buffer| (buffer, left)))
            .flatten();
        if blurring.is_some() {
            window.request_animation_frame();
        }
        canvas(move |_, _, _| blurring, blur).size_full()
    }
}

/// `area`, all that's drawn where a tab goes, with what's shown there coming into focus over it,
/// `focusing`: blurred over all of it right after it's painted, under what floats over it, and
/// drawn anew only when it's told to be, not with the shell around it.
pub(super) fn over(area: Div, focusing: Entity<IntoFocus>) -> Div {
    let laid = StyleRefinement::default()
        .absolute()
        .top_0()
        .left_0()
        .size_full();
    area.relative().child(focusing.cached(laid))
}

/// What's drawn under `bounds` drawn again blurred as far as `blurring` says, rounded as an
/// island is.
fn blur(bounds: Bounds<Pixels>, blurring: Option<Blurring>, window: &mut Window, cx: &mut App) {
    if let Some((buffer, left)) = blurring {
        into_focus::paint(bounds, &buffer, left, theme::CARD_RADIUS, window, cx);
    }
}

#[cfg(test)]
mod tests;
