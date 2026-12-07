//! The backdrop behind a chat (`docs/chat-backdrop.md`), and behind files, diffs, terminals, the
//! explorers and devices: the part of the screen's wallpaper the pane covers, dithered in its own
//! colours, faint, and fading out towards the bottom, as Monodrive's Dither effect looks
//! (github.com/donnes/monodrive, MIT).

mod astc;
mod dynamic;
mod element;
mod layout;
mod make;
mod screens;
#[cfg(test)]
mod tests;
mod texture;
#[cfg(feature = "visual-check")]
pub mod visual;
mod wallpaper;
mod watch;

use gpui_kit::{AnyElement, App, ElementId, IntoElement as _};

pub use astc::Blocks;
pub use screens::{look_again, memory};
pub use watch::init;

use crate::model::{Content, Editor, Pane};
use crate::settings::{self, Surface};

/// The backdrop behind `surface`, filling its parent, which must be `relative`; none while it's
/// turned off there, and the card shows. `id` tells it from the others drawn in the window.
pub fn backdrop(surface: Surface, id: impl Into<ElementId>, cx: &App) -> Option<AnyElement> {
    let settings = settings::get(cx).chat_backdrop;
    let id = id.into();
    settings
        .shows(surface)
        .then(|| element::Picture { settings, id }.into_any_element())
}

/// The backdrop behind what `pane` shows; none behind a page, whose view covers it.
pub fn behind(pane: &Pane, cx: &App) -> Option<AnyElement> {
    let surface = match &pane.content {
        Content::Browser(_) | Content::Launcher => return None,
        Content::Chat(_) => Surface::Chat,
        Content::Terminal(_) | Content::CliChat(_) => Surface::Terminal,
        Content::Editor(Editor::Changes(_)) => Surface::Diff,
        Content::Editor(Editor::Untitled | Editor::File(_)) => Surface::Files,
        Content::Desktop(_) | Content::Device(_) => Surface::Devices,
    };
    backdrop(surface, ElementId::NamedInteger("chat-backdrop".into(), pane.id), cx)
}
