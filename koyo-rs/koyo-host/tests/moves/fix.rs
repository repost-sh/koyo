//! The worktree the undo and cut tests move, and what they find once the move has settled.

use std::fs;
use std::path::PathBuf;

use koyo_workspace_control::{Reason, Unmovable, Worktree};

use crate::{Host, failed, origin, settled, until_kept};

/// A worktree `fix` of `a`'s clone of the test repository, which `b` has a clone of too, with a
/// change, an untracked file and a `.env` in it, and its status then.
pub(crate) struct Fix {
    pub(crate) app_a: PathBuf,
    pub(crate) app_b: PathBuf,
    pub(crate) worktree: Worktree,
    pub(crate) left: String,
}

impl Fix {
    pub(crate) fn on(a: &Host, b: &Host) -> Fix {
        let seed = origin(a);
        let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
        let worktree = a.worktree(&app_a, "fix");
        fs::write(worktree.path.join("README.md"), "changed\n").unwrap();
        fs::write(worktree.path.join("notes.txt"), "notes\n").unwrap();
        fs::write(worktree.path.join(".env"), "SECRET=1\n").unwrap();
        let left = a.status(&worktree.path);
        Fix {
            app_a,
            app_b,
            worktree,
            left,
        }
    }

    /// Starts moving it from `a` to `b`, with its `.env`.
    pub(crate) fn start(&self, a: &Host, b: &Host) {
        let id = &self.worktree.id;
        let files = vec![".env".to_owned()];
        a.client
            .start_move(&self.app_a, id, b.device(), files)
            .unwrap();
    }

    /// Waits until it couldn't move from `a` to `b`, and checks the move was undone on both:
    /// current on `a` alone, as it was, and nothing of the move kept on either. Why it
    /// couldn't.
    pub(crate) fn undone(&self, a: &Host, b: &Host) -> Unmovable {
        let id = &self.worktree.id;
        let unmovable = failed(&a.follow(&self.app_a), id);
        assert!(
            matches!(unmovable.reason, Reason::Failed { .. }),
            "{unmovable:?}"
        );
        let here = a.listed(&self.app_a, id).unwrap();
        assert_eq!((&here.path, here.moves), (&self.worktree.path, 0));
        assert_eq!(a.status(&here.path), self.left);
        let env = fs::read_to_string(here.path.join(".env")).unwrap();
        assert_eq!(env, "SECRET=1\n");
        assert_eq!(self.koyo_refs(a, b), (String::new(), String::new()));
        assert!(b.listed(&self.app_b, id).is_none());
        assert!(!b.root.join("w/app/fix").exists(), "b's checkout went");
        let branch = b.git(&self.app_b, &["branch", "--list", "fix"]);
        assert_eq!(branch, "", "and its branch");
        assert!(settled(a) && settled(b));
        unmovable
    }

    /// Waits until the move from `a` to `b` settled, and checks it was finished: current on `b`
    /// alone, as it was on `a`, `a`'s copy parked, and nothing else of the move kept on either.
    pub(crate) fn finished(&self, a: &Host, b: &Host) {
        let id = &self.worktree.id;
        until_kept(a, |_| settled(a));
        assert!(settled(b));
        assert!(a.listed(&self.app_a, id).is_none(), "a's copy is parked");
        let there = b.listed(&self.app_b, id).unwrap();
        assert_eq!(there.moves, 1);
        assert_eq!(b.status(&there.path), self.left);
        let parked = format!("refs/koyo/parked/{id}/work\n");
        assert_eq!(self.koyo_refs(a, b), (parked, String::new()));
    }

    /// The refs Koyo keeps in `a`'s clone and in `b`'s.
    fn koyo_refs(&self, a: &Host, b: &Host) -> (String, String) {
        (a.koyo_refs(&self.app_a), b.koyo_refs(&self.app_b))
    }
}
