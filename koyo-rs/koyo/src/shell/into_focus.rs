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
//! What's shown is noted as the tab's place is prepainted, which it is whenever the shell is
//! drawn anew, as it is for any change of what it shows, in state kept with the window's
//! drawing: the window's first frame notes it without a fade, and so does the first frame that
//! shows a tab after frames that showed none, as the window opens and its projects load.

use std::time::{Duration, Instant};

use gpui_kit::{
    App, Bounds, Div, ElementId, ParentElement as _, Pixels, Styled as _, Window, canvas,
};
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

use super::Shared;
use crate::model::Win;
use crate::settings;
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

/// `area`, all that's drawn where a tab goes, `shown` there, with what's shown coming into focus
/// over it as it takes the place of something else: noted as it's prepainted, and blurred over
/// all of it right after it's painted, under what floats over it.
pub(super) fn over(area: Div, shown: Option<Shown>) -> Div {
    let note = move |_: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        noted(shown, window, cx)
    };
    area.relative()
        .child(canvas(note, blur).absolute().top_0().left_0().size_full())
}

/// Notes that the window draws `shown` where a tab goes this frame: what's to blur over it, while
/// it comes into focus, for which another frame is asked for.
fn noted(shown: Option<Shown>, window: &mut Window, cx: &mut App) -> Option<Blurring> {
    let now = cx.background_executor().now();
    let length = settings::get(cx).focus_fade();
    let key = ElementId::Name("tab-into-focus".into());
    let focusing = window.use_keyed_state(key, cx, |_, _| Focusing::new(shown));
    let blurring = focusing.update(cx, |focusing, _| {
        focusing.note(shown, now);
        let left = focusing.left(now, length);
        if left <= 0. {
            return None;
        }
        focusing.buffer().map(|buffer| (buffer, left))
    });
    if blurring.is_some() {
        window.request_animation_frame();
    }
    blurring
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
