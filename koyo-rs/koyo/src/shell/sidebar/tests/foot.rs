//! The sidebar's foot (`foot.rs`): its one line, the fixed-width usage button, and the sliding
//! spaces carousel inline between Settings and the right capsule.

use gpui_kit::{TestAppContext, px};

use super::super::foot::carousel_layout;
use super::space_switch::in_spaces;
use super::tab_places::bounds;
use crate::accounts::tests::two_in_pool;
use crate::settings;
use crate::test_support::draw;

/// However many spaces there are and however wide the sidebar is, the spaces carousel always
/// stays inline on the foot bar clear of Settings and the accounts capsule.
#[gpui_kit::test]
fn the_spaces_carousel_stays_inline_and_clear_of_the_side_buttons(cx: &mut TestAppContext) {
    let (window, _shell, _) = in_spaces("foot-line", (2, [("app", 0)]), cx);
    let _accounts = two_in_pool(cx);
    for (wide, count) in [(260., 2), (260., 4), (260., 8), (370., 8), (200., 2), (200., 6)] {
        cx.update(|cx| {
            settings::update(cx, |settings| {
                settings.sidebar_width = wide;
                while settings.spaces.len() < count {
                    settings.add_space();
                }
                settings.spaces.truncate(count);
                settings.space = count / 2;
            });
        });
        draw(window, cx);
        draw(window, cx);
        let of = |name: &str, cx: &mut TestAppContext| bounds(window, name, cx);
        let (foot, marks) = (of("sidebar-foot", cx), of("sidebar-foot-marks", cx));
        let (gear, accounts) = (of("sidebar-foot-settings", cx), of("accounts-button", cx));
        let what = format!("{count} spaces, {wide} wide: {marks:?} in {foot:?}");
        let level = (marks.center().y - gear.center().y).as_f32().abs() < 0.51;
        assert!(level, "always inline on the foot bar, {what}");
        assert!(marks.left() >= gear.right() + px(7.5), "clear of Settings, {what}");
        assert!(marks.right() + px(7.5) <= accounts.left(), "clear of the accounts, {what}");
    }
}

#[test]
fn carousel_window_slides_with_edge_peeks_when_spaces_exceed_available_room() {
    let start = carousel_layout(8, 0, 228., 64.);
    assert_eq!(start.visible.start, 0);
    assert!(!start.has_before);
    assert!(start.has_after);

    let middle = carousel_layout(8, 4, 228., 64.);
    assert!(middle.visible.contains(&4));
    assert!(middle.has_before);
    assert!(middle.has_after);

    let end = carousel_layout(8, 7, 228., 64.);
    assert_eq!(end.visible.end, 8);
    assert!(end.has_before);
    assert!(!end.has_after);
}
