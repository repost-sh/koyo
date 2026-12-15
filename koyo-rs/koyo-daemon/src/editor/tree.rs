//! Where an install's Editor server is.

use std::path::{Path, PathBuf};

use super::node_in;

/// The server's tree in the install whose program is `program`: beside it on a server
/// (`<root>/current/editor-server`, as `koyo install` lays a release out), in the bundle's
/// resources on a Mac, or, for a debug build, where `script/editor-server` assembles it. None
/// when the install has none.
#[must_use]
pub fn tree(program: &Path) -> Option<PathBuf> {
    let beside = program.with_file_name("editor-server");
    let bundled = (program.parent())
        .and_then(Path::parent)
        .map(|contents| contents.join("Resources/editor-server"));
    let built = cfg!(debug_assertions)
        .then(|| Path::new(env!("KOYO_TARGET_DIR")).join("editor-server"));
    [Some(beside), bundled, built]
        .into_iter()
        .flatten()
        .find(|tree| node_in(tree).is_file())
}
