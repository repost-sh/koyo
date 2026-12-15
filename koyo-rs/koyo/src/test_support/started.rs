//! The app as a test or a visual check starts it: set up as the app sets itself up, with the
//! right to block lent where nothing draws.

use gpui_kit::App;

use crate::blocking::in_test;

/// What the app sets up before its first window, as a test or a visual check sets it up.
pub fn init(cx: &mut App) {
    in_test(|may| drop(crate::init(cx, may)));
}

/// What the app sets up before its first window, and the window the data folder keeps, carried
/// over as the app carries it at launch: as a visual check opens the app.
#[cfg(feature = "visual-check")]
pub fn launch(cx: &mut App) -> crate::shell::KeptWindow {
    in_test(|may| {
        let naming = crate::init(cx, may);
        crate::shell::KeptWindow::read(&naming, may)
    })
}

/// The settings started as the app starts them; a test's keep no file.
#[cfg(test)]
pub fn init_settings(cx: &mut App) {
    in_test(|may| crate::settings::init(cx, None, &crate::place::before::Naming::default(), may));
}
