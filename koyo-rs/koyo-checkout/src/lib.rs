//! What a checkout on this machine changed and how its branch stands, kept as they change without
//! reading everything again: what each of its project's reports means for its diff ([`Touched`]),
//! the changes as they're kept, and what to read again of them ([`Kept`]), and what's known of its
//! branch against its remote and on GitHub, and when that's asked again ([`Known`]). The app keeps
//! so the checkout its window shows, and the workspace service the ones its clients follow, each
//! on a runtime of its own, as nothing here waits or runs anything: [`open`], [`Reading::run`] and
//! [`Step::run`] block, on git, the disk or the network.

mod kept;
mod reread;
mod standing;
mod touched;

#[cfg(test)]
mod testing;

use std::path::{Path, PathBuf};

use koyo_git::{Checkout as Git, HeadAt};
use koyo_project::GitDirs;

pub use kept::{Kept, Moved, Reading};
pub use reread::Read;
pub use standing::{Found, GOOD_FOR, Known, Step};
pub use touched::{Touched, touched};

/// A checkout's root as the file system names it, its links followed, so two paths to one
/// checkout open one project. Only [`open`] makes one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CheckoutRoot(PathBuf);

impl CheckoutRoot {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

/// Git opened on a checkout, its folders as its project takes them, its root, and where its
/// `HEAD` is, none where git can't say.
pub struct Opened {
    pub git: Git,
    pub dirs: GitDirs,
    pub root: CheckoutRoot,
    pub head: Option<HeadAt>,
}

/// Git opened on the checkout at `path`.
///
/// # Errors
/// Git's, when there's no checkout there it can open.
pub fn open(path: &Path) -> koyo_git::Result<Opened> {
    let git = Git::open(path)?;
    let (git_dir, common_dir) = git.git_dirs();
    let dirs = GitDirs {
        git_dir,
        common_dir,
    };
    let root = CheckoutRoot(
        std::fs::canonicalize(git.root()).unwrap_or_else(|_| git.root().to_owned()),
    );
    let head = git.head().ok();
    Ok(Opened {
        git,
        dirs,
        root,
        head,
    })
}
