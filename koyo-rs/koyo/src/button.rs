//! The button Koyo draws itself, which every one of them is drawn from: a press on it leaves
//! the keyboard where it was (`shell/keys.rs`), as a press on the kit's `Button` does.
//!
//! GPUI gives the keyboard to what tracks a focus under a press, in the end the window's root
//! (`Shell`'s), which is how a press on the chat's background or the sidebar takes it out of a
//! pane. A button isn't that: the person presses **Show more**, a tab's × or **Try Again** and
//! goes on typing where they were.
//!
//! What else its press does is each button's own. One on a pane's header, on a tab or in a
//! field stops its press there too, so that what it's on isn't dragged, picked or typed in
//! (`theme::header::frame`, `shell::loose_close`, `browser::site`).

use gpui_kit::{Div, ElementId, InteractiveElement as _, Stateful, div};

/// A button known as `id`, with nothing drawn yet: what it shows, how it looks and what a
/// click on it does are whoever draws it's to add. A press on it, with any of the mouse's
/// buttons, moves the keyboard nowhere.
pub fn bare(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).on_any_mouse_down(|_, window, _| window.prevent_default())
}
