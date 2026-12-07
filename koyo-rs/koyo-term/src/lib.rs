//! The terminal as the app shows it: the GPUI view and element that paint the frames a VT
//! thread publishes, on top of the client of the daemon and the VT thread, which draw nothing
//! (`koyo_term_session`). See `docs/terminals.md` section 7.

mod element;
mod fit;
mod glyphs;
mod input;
mod keys;
mod links;
mod own;
mod paint;
mod paste;
mod sprite;
mod view;

pub use fit::Scale;
pub use glyphs::Look;
pub use koyo_term_session::{Attachment, Connector, Notice, Presence, Stream, TermClient};
pub use links::{LinkTarget, link_target};
pub use own::OwnTerminals;
pub use view::{
    CONTEXT, Copy, MAC_EDITING, Paste, ScrollPageDown, ScrollPageUp, ScrollToBottom, ScrollToTop,
    Source, TerminalEvent, TerminalView, ToggleResponsive,
};

/// Binds the terminal view's keys; call once when the app starts.
pub fn init(cx: &mut gpui_kit::App) {
    view::bind_keys(cx);
}
