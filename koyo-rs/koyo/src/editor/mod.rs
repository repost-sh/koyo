//! The Editor, as the rest of Koyo speaks of it: VS Code's workbench in a tab, one for each
//! worktree, in place of an editor, a diff viewer and a file tree of Koyo's own. What an
//! editor does is the workbench's, with its own keys, so Koyo asks little of it: to show a
//! file where a link points ([`Show`], [`Place`]), or what changed. None of this reaches into
//! another part of Koyo, so any part can name it. The Editor itself, its server and its link
//! to the workbench, is the browser's (`browser/editor`), whose engine it's shown in.

mod place;

use gpui_kit::{App, KeyBinding, actions};

pub use place::{At, Place};

/// What a worktree's Editor is asked to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Show {
    /// A file, the cursor at a place in it.
    File(Place),
    /// What changed since the last commit, in the workbench's own Source Control.
    Changes,
}

actions!(
    editor,
    [
        /// The worktree's Editor as it is, where the person asks for it: ⌘⇧E.
        ShowEditor,
        /// What changed, in the Editor where the person asks for it: View › Changes.
        ShowChanges,
        /// What changed, in the Editor in a tab of its own wherever the person is: the chat
        /// details card's changes row.
        ShowChangesInTab
    ]
);

/// The key context of the Editor's workbench, which its page and its pane carry.
pub const WORKBENCH: &str = "Editor";

/// ⌘⇧E shows the selected worktree's Editor. Inside the Editor the workbench is offered every
/// key before Koyo's bindings (`koyo_seam::keys`), so there the key is its own, as ⌘W, ⌘P
/// and ⌃⇥ are.
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("cmd-shift-e", ShowEditor, None)]);
}
