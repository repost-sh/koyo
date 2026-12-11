//! The service's values as the window's model has them, and back: a worktree as its host lists
//! it, by its id, its checkout as git's (`koyo_git::Worktree`), which the sidebar and every tab go
//! by, its moves and its container (`place::Listed`); a branch and a start as git's
//! (`koyo_git::Ref`, `koyo_git::Start`), which the New Worktree dialog lists and names; and who
//! a commit is by as git says it (`koyo_git::Signature`), whom a save's commit is by.

use koyo_workspace_control::{Head, Identity, Ref, Signature, Start, Worktree};

use crate::place::Listed;

pub(crate) fn worktree(worktree: Worktree) -> Listed {
    let checkout = koyo_git::Worktree {
        path: worktree.path,
        head: git_head(worktree.head),
        is_main: worktree.main,
    };
    Listed {
        id: worktree.id,
        worktree: checkout,
        moves: worktree.moves,
        moving: worktree.moving,
        container: worktree.container,
    }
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

/// Who a commit is by, as git says it, in the wire's form.
pub(crate) fn signature(by: koyo_git::Signature) -> Signature {
    let identity = |(name, email)| Identity { name, email };
    Signature {
        author: identity(by.author),
        committer: identity(by.committer),
    }
}
