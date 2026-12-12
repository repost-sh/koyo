//! A file opened in the workspace, from a link in a terminal or a chat, a chat's changed
//! files, Go to File or an agent, and where it goes (`open`): a picture, a drawing or a PDF to
//! a tab of its own that shows it as what it is (`pane`, over `crate::viewer`), anything else
//! to its checkout's Editor.

mod crumbs;
mod open;
mod pane;

pub use pane::{ViewerPane, WantsText};
