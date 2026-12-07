//! The service's values as the window's model has them, and back: a checkout by its id, as git's
//! (`koyo_git::Worktree`), which the sidebar and every tab go by, and a branch and a start as
//! git's (`koyo_git::Ref`, `koyo_git::Start`), which the New Worktree dialog lists and names.

use koyo_workspace_control::{Head, Ref, Start, Worktree, WorktreeId};

pub(crate) fn worktree(worktree: Worktree) -> (WorktreeId, koyo_git::Worktree) {
    let checkout = koyo_git::Worktree {
        path: worktree.path,
        head: git_head(worktree.head),
        is_main: worktree.main,
    };
    (worktree.id, checkout)
}

pub(crate) fn git_head(head: Head) -> koyo_git::Head {
    match head {
        Head::Branch(branch) => koyo_git::Head::Branch(branch),
        Head::Detached(commit) => koyo_git::Head::Detached(commit),
    }
}

pub(crate) fn wire_head(head: koyo_git::Head) -> Head {
    match head {
        koyo_git::Head::Branch(branch) => Head::Branch(branch),
        koyo_git::Head::Detached(commit) => Head::Detached(commit),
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
