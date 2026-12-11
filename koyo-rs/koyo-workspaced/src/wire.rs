//! Git's values in their wire form and back (`koyo_workspace_control::model`).

use std::path::Path;

use koyo_workspace_control::{
    Code, Failure, Head, Identity, Key, Loss, Moving, OfferedFile, Operation, Prefix, Project,
    Projects, Reason, Ref, Sent, Signature, Start, Worktree,
};

use crate::record::Record;

/// The checkout `worktree`, a folder, as Koyo's record of it says, and its move from here, if
/// any.
pub fn worktree(worktree: koyo_git::Worktree, record: Record, moving: Option<Moving>) -> Worktree {
    Worktree {
        id: record.id,
        path: worktree.path,
        head: head(worktree.head),
        main: worktree.is_main,
        moves: record.moves,
        moving,
        container: None,
    }
}

pub fn head(head: koyo_git::Head) -> Head {
    match head {
        koyo_git::Head::Branch(branch) => Head::Branch(branch),
        koyo_git::Head::Detached(commit) => Head::Detached(commit),
    }
}

/// A worktree's work as it left, as the wire says it.
pub fn sent(snapshot: koyo_git::Snapshot) -> Sent {
    Sent {
        tip: snapshot.tip,
        staged: snapshot.staged,
        work: snapshot.work,
    }
}

/// A worktree's work as it left, as git keeps it.
pub fn snapshot(sent: &Sent) -> koyo_git::Snapshot {
    koyo_git::Snapshot {
        tip: sent.tip.clone(),
        staged: sent.staged.clone(),
        work: sent.work.clone(),
    }
}

/// Who commits in `repo` ([`koyo_git::Repo::identity`]), whom a container made from it commits
/// as.
pub fn identity(repo: &koyo_git::Repo) -> Option<Identity> {
    repo.identity().map(|(name, email)| Identity { name, email })
}

/// Who a commit is by, as git takes it.
pub fn signature(by: Signature) -> koyo_git::Signature {
    koyo_git::Signature {
        author: (by.author.name, by.author.email),
        committer: (by.committer.name, by.committer.email),
    }
}

/// An ignored file a first arrival offers.
pub fn offered(file: koyo_git::OfferedFile) -> OfferedFile {
    OfferedFile {
        path: file.path,
        size: file.size,
    }
}

pub fn loss(loss: koyo_git::Loss) -> Loss {
    Loss {
        head: head(loss.head),
        tip: loss.tip,
        changes: loss.changes,
        ignored: loss.ignored,
        unmerged: loss.unmerged,
        made_here: loss.made_here,
    }
}

/// The loss a caller was shown, as git compares it with what removing would lose now.
pub fn shown(loss: Loss) -> koyo_git::Loss {
    koyo_git::Loss {
        head: match loss.head {
            Head::Branch(branch) => koyo_git::Head::Branch(branch),
            Head::Detached(commit) => koyo_git::Head::Detached(commit),
        },
        tip: loss.tip,
        changes: loss.changes,
        ignored: loss.ignored,
        unmerged: loss.unmerged,
        made_here: loss.made_here,
    }
}

pub fn to_ref(branch: koyo_git::Ref) -> Ref {
    match branch {
        koyo_git::Ref::Local(branch) => Ref::Local { branch },
        koyo_git::Ref::Remote { remote, branch } => Ref::Remote { remote, branch },
    }
}

pub fn from_ref(branch: Ref) -> koyo_git::Ref {
    match branch {
        Ref::Local { branch } => koyo_git::Ref::Local(branch),
        Ref::Remote { remote, branch } => koyo_git::Ref::Remote { remote, branch },
    }
}

pub fn start(start: Start) -> koyo_git::Start {
    match start {
        Start::NewBranch { base, prefix } => koyo_git::Start::NewBranch {
            base: from_ref(base),
            prefix,
        },
        Start::Existing { branch } => koyo_git::Start::Existing(from_ref(branch)),
    }
}

/// The prefix the person's own branches get, `user` answering for their GitHub user; none
/// when it's empty.
pub fn own_prefix(prefix: &Prefix, user: Option<&str>) -> Option<String> {
    match prefix {
        Prefix::GithubUser => user,
        Prefix::Custom { prefix } => Some(prefix.trim()),
        Prefix::None => None,
    }
    .filter(|prefix| !prefix.is_empty())
    .map(str::to_owned)
}

/// The host's projects, each by its main checkout and the key it's known by, in order.
pub fn projects<'a>(kept: impl Iterator<Item = (&'a Path, &'a Key)>) -> Projects {
    Projects {
        projects: kept.map(|(path, key)| project(path, key)).collect(),
    }
}

/// The project whose main checkout is `path`, known by `key`.
pub fn project(path: &Path, key: &Key) -> Project {
    Project {
        path: path.to_owned(),
        key: key.clone(),
        name: name(path, key),
    }
}

/// A project's name, which its worktrees' folder is named after: the last part of its remote's
/// path; for a key the host minted, its repository's (`koyo_git::repo_name`).
pub fn name(path: &Path, key: &Key) -> String {
    match key {
        Key::Remote { remote } => (remote.rsplit_once('/'))
            .map_or(remote.as_str(), |(_, last)| last)
            .to_owned(),
        Key::Minted { .. } => koyo_git::repo_name(path),
    }
}

pub fn git(error: koyo_git::GitError) -> Failure {
    Failure::new(Code::Git, error.message)
}

/// What stops a move, as `koyo_git` refused a step of it or failed: the reason, or what git said.
pub fn stopped(error: koyo_git::MoveError) -> Reason {
    match error {
        koyo_git::MoveError::Refused(refusal) => reason(refusal),
        koyo_git::MoveError::Failed(error) => Reason::Failed {
            detail: error.message,
        },
    }
}

/// The reason `koyo_git` refuses a step of a move with.
pub fn reason(refusal: koyo_git::Refusal) -> Reason {
    use koyo_git::Refusal;
    match refusal {
        Refusal::UnderWay(operation) => Reason::UnderWay {
            operation: match operation {
                koyo_git::Operation::Merge => Operation::Merge,
                koyo_git::Operation::Rebase => Operation::Rebase,
                koyo_git::Operation::CherryPick => Operation::CherryPick,
                koyo_git::Operation::Revert => Operation::Revert,
            },
        },
        Refusal::Submodules => Reason::Submodules,
        Refusal::LfsFiles => Reason::LfsFiles,
        Refusal::BranchAhead => Reason::BranchAhead,
        Refusal::BranchOpen => Reason::BranchOpen,
        Refusal::ParkedChanged | Refusal::NotParked => Reason::ParkedChanged,
    }
}
