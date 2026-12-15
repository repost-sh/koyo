//! The Editor: VS Code's workbench in a tab, one for each worktree (`crate::editor` has what
//! it's asked to show). One local server (`server`) serves every worktree's workbench,
//! started with the first Editor's view and ended with the last one (`service`); each tab
//! shows its worktree's folder in a page of the engine, kept apart from the person's pages
//! (`view`). A companion extension in the workbench links it to Koyo (`link`): Koyo tells it
//! what to show, and it tells Koyo what it has open, as `koyo_daemon::editor::wire` has it. A
//! worktree on another host has its Editor run there, shown here through the wire (`remote`,
//! `tunnel`).

mod link;
mod remote;
mod server;
mod service;
mod tunnel;
mod view;

use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use gpui_kit::{App, Image, ImageFormat, Styled as _, Svg, px, svg};

pub use view::{EditorEvent, EditorView};

use crate::place::{Seat, WorktreeId};

/// The worktree an Editor is of: one on this Mac, by its folder, whose server is the app's; or
/// one on another host, where its server runs, by where it is, its project's main checkout there
/// and its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    Here(PathBuf),
    On {
        seat: Seat,
        project: PathBuf,
        worktree: WorktreeId,
    },
}

impl Opened {
    /// The worktree's folder where it is.
    pub fn folder(&self) -> &std::path::Path {
        match self {
            Opened::Here(folder) => folder,
            Opened::On { seat, .. } => &seat.path,
        }
    }
}

/// Pre-starts the Editor's server and browser engine in the background when a restored window
/// already holds an Editor tab.
pub fn warm(cx: &mut App) {
    service::Editors::global(cx).update(cx, service::Editors::warm);
}

const DRAWN: &[u8] = include_bytes!("code-oss.svg");

static MARK: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(ImageFormat::Svg, DRAWN.to_vec()))
});

/// The mark of Code - OSS, the open-source VS Code the Editor is, which its tab shows as a
/// chat's shows its provider's: the workbench's own letterpress, in the mark's blue.
pub fn mark() -> Arc<Image> {
    Arc::clone(&MARK)
}

/// The same mark `size` across, in the one colour of what it's drawn in, as a button's glyph
/// is: the button that shows the Editor has it.
pub fn glyph(size: f32) -> Svg {
    svg().data(DRAWN).size(px(size)).flex_shrink_0()
}
