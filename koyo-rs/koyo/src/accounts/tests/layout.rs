//! Where the accounts' button is drawn: the sidebar's foot, once there's an account to gauge.

use gpui_kit::{TestAppContext, VisualTestContext, px};

use super::two_in_pool;
use crate::test_support::shell_with;

#[gpui_kit::test]
fn the_button_is_in_the_sidebars_foot(cx: &mut TestAppContext) {
    let (window, _) = shell_with(&[], cx);
    cx.run_until_parked();
    let drawn = &mut VisualTestContext::from_window(window, cx);
    drawn.run_until_parked();
    assert!(drawn.debug_bounds("accounts-button").is_none(), "none with no account");
    two_in_pool(cx);
    let drawn = &mut VisualTestContext::from_window(window, cx);
    drawn.run_until_parked();
    let button = (drawn.debug_bounds("accounts-button")).expect("the button is drawn");
    let foot = (drawn.debug_bounds("sidebar-foot")).expect("the sidebar's foot");
    assert!(foot.contains(&button.center()), "{button:?} in {foot:?}");
    assert!(button.top() > px(800.), "{button:?}");
    assert!(button.left() < px(200.), "{button:?}");
}
