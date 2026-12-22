//! The sidebar's foot (`foot.rs`): its one line, and the spaces' marks in the middle of it.

use gpui_kit::{TestAppContext, px};

use super::space_switch::in_spaces;
use super::tab_places::bounds;
use crate::accounts::tests::two_in_pool;
use crate::settings;
use crate::test_support::draw;

/// However many spaces there are and however wide the sidebar is, the marks are in the middle
/// of the foot: on one line with the buttons, clear of them, while they fit it, and over it
/// once they don't.
#[gpui_kit::test]
fn the_marks_are_in_the_middle_of_the_line_and_over_it_once_they_dont_fit(cx: &mut TestAppContext) {
    let (window, _shell, _) = in_spaces("foot-line", (2, [("app", 0)]), cx);
    let _accounts = two_in_pool(cx);
    for (wide, count, on_the_line) in [
        (260., 2, true),
        (260., 4, true),
        (370., 8, true),
        (200., 2, false),
        (260., 5, false),
    ] {
        cx.update(|cx| {
            settings::update(cx, |settings| {
                settings.sidebar_width = wide;
                while settings.spaces.len() < count {
                    settings.add_space();
                }
                settings.spaces.truncate(count);
                settings.space = 0;
            });
        });
        draw(window, cx);
        draw(window, cx);
        let of = |name: &str, cx: &mut TestAppContext| bounds(window, name, cx);
        let (foot, marks) = (of("sidebar-foot", cx), of("sidebar-foot-marks", cx));
        let (gear, accounts) = (of("sidebar-foot-settings", cx), of("accounts-button", cx));
        let what = format!("{count} spaces, {wide} wide: {marks:?} in {foot:?}");
        let off = (marks.center().x - foot.center().x).as_f32();
        assert!(off.abs() < 0.51, "in the middle, {what}");
        let level = (marks.center().y - gear.center().y).as_f32().abs() < 0.51;
        assert_eq!(level, on_the_line, "{what}");
        if on_the_line {
            assert!(marks.left() >= gear.right() + px(8.), "clear of Settings, {what}");
            assert!(marks.right() + px(8.) <= accounts.left(), "clear of the accounts, {what}");
        } else {
            assert!(marks.bottom() <= gear.top(), "over the line, {what}");
        }
    }
}
