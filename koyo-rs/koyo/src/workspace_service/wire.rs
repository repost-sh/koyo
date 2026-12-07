//! The service's values as the window's model has them, and back: a checkout as git's
//! (`koyo_git::Worktree`), which the sidebar and every tab go by, and a branch and a start as
//! git's (`koyo_git::Ref`, `koyo_git::Start`), which the New Worktree dialog lists and names.

use koyo_workspace_control::{Head, Ref, Start, Worktree};

pub(crate) fn worktree(worktree: Worktree) -> koyo_git::Worktree {
    koyo_git::Worktree {
        path: worktree.path,
        head: match worktree.head {
            Head::Branch(branch) => koyo_git::Head::Branch(branch),
            Head::Detached(commit) => koyo_git::Head::Detached(commit),
        },
        is_main: worktree.main,
    }
}

pub(crate) fn git_ref(branch: Ref) -> koyo_git::Ref {
    match branch {
        Ref::Local { branch } => koyo_git::Ref::Local(branch),
        Ref::Remote { remote, branch } => koyo_git::Ref::Remote { remote, branch },
    }
}

pub(crate) fn wire_ref(branch: koyo_git::Ref) -> Ref {
    match branch {
        koyo_git::Ref::Local(branch) => Ref::Local { branch },
        koyo_git::Ref::Remote { remote, branch } => Ref::Remote { remote, branch },
    }
}

pub(crate) fn start(start: koyo_git::Start) -> Start {
    match start {
        koyo_git::Start::NewBranch { base, prefix } => Start::NewBranch {
            base: wire_ref(base),
            prefix,
        },
        koyo_git::Start::Existing(branch) => Start::Existing {
            branch: wire_ref(branch),
        },
    }
}
