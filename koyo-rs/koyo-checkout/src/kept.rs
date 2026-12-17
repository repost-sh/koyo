//! A checkout's changes as they're kept, whoever keeps them: where `HEAD` was, what's stale, the
//! files as they were counted last, and why they couldn't be, if they couldn't. Nothing here
//! waits or runs anything: what keeps the checkout tells it what was touched, and runs each read
//! it gives ([`Reading`]) where that may block, one at a time.

use std::sync::Arc;

use koyo_git::{Change, Checkout as Git, HeadAt, LineCounts};

use crate::reread::{Read, Stale, read};
use crate::touched::Touched;

/// Where `HEAD` moved to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// Another commit of the branch it's on.
    Commit,
    /// Another branch, or off one.
    Branch,
}

/// A checkout kept read.
pub struct Kept {
    git: Arc<Git>,
    /// Where `HEAD` was when it was read last; none where git couldn't say, as the changes then
    /// can't be read either, which says why.
    head: Option<HeadAt>,
    /// What status listed last, the files left out of `files` included.
    listed: Vec<Change>,
    files: Vec<Arc<LineCounts>>,
    /// The lines added and removed across `files`.
    totals: (u32, u32),
    stale: Stale,
    /// Whether a read is under way.
    reading: bool,
    /// Why the changes couldn't be read last, if they couldn't.
    error: Option<String>,
    /// Whether the platform can't watch the checkout, so its changes are read once.
    unwatched: bool,
}

/// A read of what was stale, to be run where it may block and then taken in ([`Kept::took`]).
pub struct Reading {
    git: Arc<Git>,
    stale: Stale,
    listed: Vec<Change>,
    files: Vec<Arc<LineCounts>>,
}

impl Reading {
    /// Reads it.
    ///
    /// # Errors
    /// Git's, when it can't list the changes.
    pub fn run(self) -> koyo_git::Result<Read> {
        read(&self.git, &self.stale, &self.listed, self.files)
    }
}

impl Kept {
    /// The checkout `git` is open on, its `HEAD` at `head`, with everything of it to read.
    pub fn new(git: Git, head: Option<HeadAt>) -> Self {
        Kept {
            git: Arc::new(git),
            head,
            listed: Vec::new(),
            files: Vec::new(),
            totals: (0, 0),
            stale: Stale::everything(),
            reading: false,
            error: None,
            unwatched: false,
        }
    }

    pub fn git(&self) -> &Arc<Git> {
        &self.git
    }

    /// The files changed, each with the lines it adds and removes, as last counted.
    pub fn files(&self) -> &[Arc<LineCounts>] {
        &self.files
    }

    /// The lines added and removed across the files.
    pub fn totals(&self) -> (u32, u32) {
        self.totals
    }

    /// Whether the changes could be read last: where they couldn't, the files are the ones
    /// counted before.
    pub fn reads(&self) -> bool {
        self.error.is_none()
    }

    /// What was `touched` is to be read again. Whether `HEAD` may have moved with it, which is
    /// to be read then, and taken in ([`Kept::head_at`]): a branch written, or the platform losing
    /// track of the checkout, may have left it where it was.
    pub fn touched(&mut self, touched: Vec<Touched>) -> bool {
        let head = (touched.iter())
            .any(|touched| matches!(touched, Touched::Head | Touched::Everything));
        self.stale.add(touched);
        head
    }

    /// `HEAD` is at `head` now: where it moved to, if it did.
    pub fn head_at(&mut self, head: Option<HeadAt>) -> Option<Moved> {
        if self.head == head {
            return None;
        }
        let was = std::mem::replace(&mut self.head, head);
        let branch = |head: &Option<HeadAt>| head.as_ref().map(|head| head.branch().map(str::to_owned));
        Some(if branch(&was) == branch(&self.head) {
            Moved::Commit
        } else {
            Moved::Branch
        })
    }

    /// The read of what's stale, begun; none while nothing is, or while one is under way, after
    /// which what went stale meanwhile is read.
    pub fn begin(&mut self) -> Option<Reading> {
        if self.reading || self.stale.is_empty() {
            return None;
        }
        self.reading = true;
        Some(Reading {
            git: Arc::clone(&self.git),
            stale: std::mem::take(&mut self.stale),
            listed: std::mem::take(&mut self.listed),
            files: self.files.clone(),
        })
    }

    /// Takes in what the read begun last found. Why it couldn't be read is logged once rather
    /// than again each time a write is noticed.
    pub fn took(&mut self, read: koyo_git::Result<Read>) {
        self.reading = false;
        match read {
            Ok(read) => {
                self.listed = read.listed;
                self.totals = read.totals;
                self.files = read.files;
                self.error = None;
            }
            Err(error) => {
                if self.error.as_ref() != Some(&error.message) {
                    let root = self.git.root().display();
                    log::warn!("couldn't read the changes in {root}: {error}");
                }
                self.error = Some(error.message);
            }
        }
    }

    /// The platform can't watch the checkout, for `why`, which is logged once: its changes are
    /// read once rather than as they happen.
    pub fn unwatched(&mut self, why: &str) {
        if !std::mem::replace(&mut self.unwatched, true) {
            let root = self.git.root().display();
            log::warn!("can't follow the changes in {root}, so they're read once: {why}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::testing::{git, scratch};

    /// A repository of one commit on `main`, kept, and its folder.
    fn kept(name: &str) -> (Kept, PathBuf) {
        let root = scratch(name);
        git(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("a.txt"), "a\n").unwrap();
        git(&root, &["add", "--all"]);
        git(&root, &["commit", "-q", "-m", "a"]);
        let opened = crate::open(&root).unwrap();
        (Kept::new(opened.git, opened.head), root)
    }

    #[test]
    fn one_read_runs_at_a_time_and_what_went_stale_meanwhile_is_read_after() {
        let (mut kept, root) = kept("kept-reads");
        let first = kept.begin().unwrap();
        std::fs::write(root.join("a.txt"), "a\nb\n").unwrap();
        assert!(!kept.touched(vec![Touched::File("a.txt".into())]));
        assert!(kept.begin().is_none(), "one is under way");
        kept.took(first.run());
        let second = kept.begin().unwrap();
        kept.took(second.run());
        assert_eq!((kept.files().len(), kept.totals()), (1, (1, 0)));
        assert!(kept.begin().is_none(), "nothing is stale");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_commit_moves_head_on_its_branch_and_a_switch_to_another() {
        let (mut kept, root) = kept("kept-head");
        let head = |kept: &Kept| kept.git().head().ok();
        assert!(kept.touched(vec![Touched::Head]));
        let at = head(&kept);
        assert_eq!(kept.head_at(at), None, "it's where it was");
        git(&root, &["commit", "-q", "--allow-empty", "-m", "b"]);
        let at = head(&kept);
        assert_eq!(kept.head_at(at), Some(Moved::Commit));
        git(&root, &["switch", "-q", "-c", "side"]);
        let at = head(&kept);
        assert_eq!(kept.head_at(at), Some(Moved::Branch));
        let _ = std::fs::remove_dir_all(&root);
    }
}
