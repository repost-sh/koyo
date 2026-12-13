use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;

use super::{Focusing, Shown};
use crate::budget::built_after;
use crate::model::NewPane;
use crate::settings;
use crate::test_support::{draw, shell_on};

const LENGTH: Duration = Duration::from_millis(180);

/// What the window draws comes into focus only in the place of something else it showed: not
/// in the window's first frame, nor as the first tab it shows after none, nor drawn again; a tab
/// of pages alone, which the window doesn't draw, ends one that was coming into focus.
#[test]
fn what_the_window_draws_comes_into_focus_only_in_the_place_of_something_else() {
    let at = Instant::now();
    let later = |ms: u64| at + Duration::from_millis(ms);
    let chat = Shown::Tab { key: 1, drawn: true };
    let file = Shown::Tab { key: 2, drawn: true };
    let pages = Shown::Tab { key: 3, drawn: false };

    let mut focusing = Focusing::new(Some(chat));
    focusing.note(Some(chat), at);
    assert!(focusing.left(at, LENGTH) <= 0., "the window's first frame");

    focusing.note(Some(file), at);
    let start = focusing.left(at, LENGTH);
    assert!((start - 1.).abs() < f32::EPSILON, "another tab starts all blurred: {start}");
    focusing.note(Some(file), later(90));
    let half = focusing.left(later(90), LENGTH);
    assert!(half > 0. && half < 0.2, "drawn again, it goes on easing: {half}");
    assert!(focusing.left(later(180), LENGTH) <= 0., "sharp at its end");
    assert_eq!(focusing.began, None, "which ends it");

    focusing.note(Some(Shown::Settings), later(200));
    assert!(focusing.left(later(200), LENGTH) > 0., "the Settings tab in its place");
    focusing.note(Some(pages), later(210));
    assert!(focusing.left(later(210), LENGTH) <= 0., "pages bring their own picture");

    focusing.note(None, later(300));
    focusing.note(Some(chat), later(310));
    assert!(
        focusing.left(later(310), LENGTH) > 0.,
        "a tab after a note, in the place of the last one shown"
    );

    let mut opening = Focusing::new(None);
    opening.note(Some(chat), at);
    assert!(opening.left(at, LENGTH) <= 0., "the first tab a window shows");
}

/// A tab shown in another's place asks for a frame at each display frame until the length the
/// settings say has gone, and none after: 180 ms of frames 60 a second is 11 frames more than
/// the same switch with no length. Its blur is painted as the shell draws, which builds the
/// shell at each of them.
#[gpui_kit::test]
fn a_tab_shown_in_anothers_place_asks_for_frames_while_it_comes_into_focus(
    cx: &mut TestAppContext,
) {
    let (window, shell, _) = shell_on("into-focus-frames", cx);
    let mut keys = Vec::new();
    for _ in 0..2 {
        keys.push(shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                shared.workspace.new_tab(by, NewPane::Terminal);
                cx.notify();
                shared.shown_tab_key(by).unwrap()
            })
        }));
        draw(window, cx);
    }
    let switch = |to: u64| {
        let shell = shell.clone();
        move |cx: &mut TestAppContext| {
            shell.update(cx, |shell, cx| assert!(shell.show_tab_holding(to, cx)));
        }
    };
    let length = |ms: u64, cx: &mut TestAppContext| {
        cx.update(|cx| settings::update(cx, |settings| settings.focus_fade_ms = ms));
    };

    length(0, cx);
    let at_once = built_after(window, cx, switch(keys[0]));
    length(180, cx);
    let easing = built_after(window, cx, switch(keys[1]));
    assert_eq!(
        (easing.frames - at_once.frames, easing.shell - at_once.shell),
        (11, 11),
        "{easing:?} where {at_once:?}"
    );
}
