//! The windows a shell draws: the main window, as the app starts and as it's opened again, and a
//! window a tab or a project is torn off into. Each is a whole window, its sidebar, its panels
//! and its keyboard its own, drawing what it holds of the app's projects and tabs (`Shared`).

use gpui_kit::base::Root;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, DisplayId, Entity, Styled as _, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, point, px, size, transparent_black,
};

use super::{Shared, Shell};
use crate::model::Win;
use crate::{popup, theme, window_options};

/// Opens the main window at `bounds`, its shell drawing `shared`.
pub fn open_main_window(
    shared: Entity<Shared>,
    bounds: WindowBounds,
    cx: &mut App,
) -> gpui_kit::Result<AnyWindowHandle> {
    open_window(shared, Win::Main, (bounds, None), false, cx)
}

/// Opens window `win` at `bounds` on `display`, the main one when none's given, its shell drawing
/// what it holds of `shared`: `unseen`, it's on the screen and draws, but it's see-through and
/// doesn't take the keyboard until it's shown (`native::screen::seen`), as a window growing out
/// of a card does (`torn/arrive.rs`). A window torn off has its frames readable from its first,
/// so its picture is taken with the first frame that asks for one, as it grows out of its card
/// or shrinks back into its row (`pictures/window.rs`).
pub fn open_window(
    shared: Entity<Shared>,
    win: Win,
    (bounds, display): (WindowBounds, Option<DisplayId>),
    unseen: bool,
    cx: &mut App,
) -> gpui_kit::Result<AnyWindowHandle> {
    let options = WindowOptions {
        show: !unseen,
        focus: !unseen,
        window_bounds: Some(bounds),
        display_id: display,
        window_min_size: Some(size(px(820.), px(520.))),
        window_background: WindowBackgroundAppearance::Blurred,
        app_owns_titlebar_drag: true,
        titlebar: Some(TitlebarOptions {
            title: Some("Koyo".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(
                px(theme::TRAFFIC_LIGHTS_LEFT),
                px(theme::TRAFFIC_LIGHTS_TOP),
            )),
        }),
        ..window_options::base()
    };
    let opened = cx.open_window(options, |window, cx| {
        if win != Win::Main {
            window.read_frames();
        }
        if unseen && let Some(native) = crate::native::window::ns_window(window) {
            crate::native::screen::unseen(&native);
        }
        theme::follow_window_appearance(window);
        let shell = cx.new(|cx| Shell::new(window, shared, win, cx));
        cx.new(|cx| Root::new(shell, window, cx).bg(transparent_black()))
    })?;
    popup::refresh_edge(opened.into(), cx);
    Ok(opened.into())
}
