//! A host's projects, their worktrees, what a new one starts from and what removing one would
//! lose, as the wire says them.

use koyo_gateway_wire::System;
use koyo_proto::workspace::v1 as pb;

use super::{Invalid, count, known, path, required, text};
use crate::model::{
    Head, Identity, Key, Loss, Prefix, Project, Ref, Signature, Start, Terminal, Worktree,
    WorktreeId,
};
use crate::moves::OfferedFile;

impl From<Project> for pb::Project {
    fn from(project: Project) -> Self {
        pb::Project {
            path: text(&project.path),
            key: Some(project.key.into()),
            name: project.name,
        }
    }
}

impl TryFrom<pb::Project> for Project {
    type Error = Invalid;

    fn try_from(project: pb::Project) -> Result<Self, Invalid> {
        Ok(Project {
            path: path(project.path),
            key: required(project.key, "a project's key")?.try_into()?,
            name: project.name,
        })
    }
}

impl From<Key> for pb::Key {
    fn from(key: Key) -> Self {
        let kind = match key {
            Key::Remote { remote } => pb::key::Kind::Remote(remote),
            Key::Minted { id } => pb::key::Kind::Minted(id),
        };
        pb::Key { kind: Some(kind) }
    }
}

impl TryFrom<pb::Key> for Key {
    type Error = Invalid;

    fn try_from(key: pb::Key) -> Result<Self, Invalid> {
        Ok(match required(key.kind, "a key's kind")? {
            pb::key::Kind::Remote(remote) => Key::Remote { remote },
            pb::key::Kind::Minted(id) => Key::Minted { id },
        })
    }
}

impl From<Worktree> for pb::Worktree {
    fn from(worktree: Worktree) -> Self {
        pb::Worktree {
            id: worktree.id.0,
            path: text(&worktree.path),
            head: Some(worktree.head.into()),
            main: worktree.main,
            moves: worktree.moves,
            moving: worktree.moving.map(Into::into),
            container: worktree.container.map(Into::into),
        }
    }
}

impl TryFrom<pb::Worktree> for Worktree {
    type Error = Invalid;

    fn try_from(worktree: pb::Worktree) -> Result<Self, Invalid> {
        Ok(Worktree {
            id: WorktreeId(worktree.id),
            path: path(worktree.path),
            head: required(worktree.head, "a worktree's head")?.try_into()?,
            main: worktree.main,
            moves: worktree.moves,
            moving: worktree.moving.map(TryInto::try_into).transpose()?,
            container: worktree.container.map(TryInto::try_into).transpose()?,
        })
    }
}

/// Worktrees as the wire carries them.
pub(super) fn worktrees(worktrees: Vec<Worktree>) -> Vec<pb::Worktree> {
    worktrees.into_iter().map(Into::into).collect()
}

/// Worktrees the wire carried.
pub(super) fn read_worktrees(worktrees: Vec<pb::Worktree>) -> Result<Vec<Worktree>, Invalid> {
    worktrees.into_iter().map(TryInto::try_into).collect()
}

impl From<Head> for pb::Head {
    fn from(head: Head) -> Self {
        let kind = match head {
            Head::Branch(branch) => pb::head::Kind::Branch(branch),
            Head::Detached(commit) => pb::head::Kind::Detached(commit),
        };
        pb::Head { kind: Some(kind) }
    }
}

impl TryFrom<pb::Head> for Head {
    type Error = Invalid;

    fn try_from(head: pb::Head) -> Result<Self, Invalid> {
        Ok(match required(head.kind, "a head's kind")? {
            pb::head::Kind::Branch(branch) => Head::Branch(branch),
            pb::head::Kind::Detached(commit) => Head::Detached(commit),
        })
    }
}

impl From<Ref> for pb::Ref {
    fn from(branch: Ref) -> Self {
        match branch {
            Ref::Local { branch } => pb::Ref {
                branch,
                remote: None,
            },
            Ref::Remote { remote, branch } => pb::Ref {
                branch,
                remote: Some(remote),
            },
        }
    }
}

impl From<pb::Ref> for Ref {
    fn from(branch: pb::Ref) -> Self {
        match branch.remote {
            Some(remote) => Ref::Remote {
                remote,
                branch: branch.branch,
            },
            None => Ref::Local {
                branch: branch.branch,
            },
        }
    }
}

impl From<Prefix> for pb::Prefix {
    fn from(prefix: Prefix) -> Self {
        let kind = match prefix {
            Prefix::GithubUser => pb::prefix::Kind::Plain(pb::prefix::Plain::GithubUser.into()),
            Prefix::Custom { prefix } => pb::prefix::Kind::Custom(prefix),
            Prefix::None => pb::prefix::Kind::Plain(pb::prefix::Plain::None.into()),
        };
        pb::Prefix { kind: Some(kind) }
    }
}

impl TryFrom<pb::Prefix> for Prefix {
    type Error = Invalid;

    fn try_from(prefix: pb::Prefix) -> Result<Self, Invalid> {
        Ok(match required(prefix.kind, "a prefix's kind")? {
            pb::prefix::Kind::Custom(prefix) => Prefix::Custom { prefix },
            pb::prefix::Kind::Plain(plain) => known(plain, "a prefix", |plain| {
                match pb::prefix::Plain::try_from(plain).ok()? {
                    pb::prefix::Plain::GithubUser => Some(Prefix::GithubUser),
                    pb::prefix::Plain::None => Some(Prefix::None),
                    pb::prefix::Plain::Unspecified => None,
                }
            })?,
        })
    }
}

impl From<Start> for pb::Start {
    fn from(start: Start) -> Self {
        let kind = match start {
            Start::NewBranch { base, prefix } => {
                pb::start::Kind::NewBranch(pb::start::NewBranch {
                    base: Some(base.into()),
                    prefix,
                })
            }
            Start::Existing { branch } => pb::start::Kind::Existing(branch.into()),
        };
        pb::Start { kind: Some(kind) }
    }
}

impl TryFrom<pb::Start> for Start {
    type Error = Invalid;

    fn try_from(start: pb::Start) -> Result<Self, Invalid> {
        Ok(match required(start.kind, "a start's kind")? {
            pb::start::Kind::NewBranch(new) => Start::NewBranch {
                base: required(new.base, "a new branch's base")?.into(),
                prefix: new.prefix,
            },
            pb::start::Kind::Existing(branch) => Start::Existing {
                branch: branch.into(),
            },
        })
    }
}

impl From<Identity> for pb::Identity {
    fn from(identity: Identity) -> Self {
        pb::Identity {
            name: identity.name,
            email: identity.email,
        }
    }
}

impl From<pb::Identity> for Identity {
    fn from(identity: pb::Identity) -> Self {
        Identity {
            name: identity.name,
            email: identity.email,
        }
    }
}

impl From<Signature> for pb::Signature {
    fn from(by: Signature) -> Self {
        pb::Signature {
            author: Some(by.author.into()),
            committer: Some(by.committer.into()),
        }
    }
}

impl TryFrom<pb::Signature> for Signature {
    type Error = Invalid;

    fn try_from(by: pb::Signature) -> Result<Self, Invalid> {
        Ok(Signature {
            author: required(by.author, "a commit's author")?.into(),
            committer: required(by.committer, "a commit's committer")?.into(),
        })
    }
}

impl From<Loss> for pb::Loss {
    fn from(loss: Loss) -> Self {
        pb::Loss {
            head: Some(loss.head.into()),
            tip: loss.tip,
            changes: loss.changes,
            ignored: loss.ignored,
            unmerged: loss.unmerged as u64,
            made_here: loss.made_here,
        }
    }
}

impl TryFrom<pb::Loss> for Loss {
    type Error = Invalid;

    fn try_from(loss: pb::Loss) -> Result<Self, Invalid> {
        Ok(Loss {
            head: required(loss.head, "a loss's head")?.try_into()?,
            tip: loss.tip,
            changes: loss.changes,
            ignored: loss.ignored,
            unmerged: count(loss.unmerged, "unmerged commits")?,
            made_here: loss.made_here,
        })
    }
}

impl From<Terminal> for pb::Terminal {
    fn from(terminal: Terminal) -> Self {
        pb::Terminal {
            name: terminal.name,
            status: koyo_proto::term::v1::Status::from(terminal.status).into(),
            reason: terminal.reason,
            chat: terminal.chat.map(|harness| harness.word().to_owned()),
        }
    }
}

impl TryFrom<pb::Terminal> for Terminal {
    type Error = Invalid;

    fn try_from(terminal: pb::Terminal) -> Result<Self, Invalid> {
        Ok(Terminal {
            name: terminal.name,
            status: koyo_term_api::convert::status(terminal.status),
            reason: terminal.reason,
            chat: terminal.chat.map(|word| word.parse().map_err(Invalid)).transpose()?,
        })
    }
}

/// Terminals as the wire carries them.
pub(super) fn terminals(terminals: Vec<Terminal>) -> Vec<pb::Terminal> {
    terminals.into_iter().map(Into::into).collect()
}

/// Terminals the wire carried.
pub(super) fn read_terminals(terminals: Vec<pb::Terminal>) -> Result<Vec<Terminal>, Invalid> {
    terminals.into_iter().map(TryInto::try_into).collect()
}

impl From<OfferedFile> for pb::OfferedFile {
    fn from(file: OfferedFile) -> Self {
        pb::OfferedFile {
            path: file.path,
            size: file.size,
        }
    }
}

impl From<pb::OfferedFile> for OfferedFile {
    fn from(file: pb::OfferedFile) -> Self {
        OfferedFile {
            path: file.path,
            size: file.size,
        }
    }
}

/// A system as the wire numbers it.
pub(super) fn system_number(system: System) -> i32 {
    let system = match system {
        System::MacOs => pb::System::Macos,
        System::Linux => pb::System::Linux,
        System::Ios => pb::System::Ios,
    };
    system.into()
}

/// A system the wire numbered.
pub(super) fn system(number: i32) -> Result<System, Invalid> {
    known(number, "a system", |number| match pb::System::try_from(number).ok()? {
        pb::System::Macos => Some(System::MacOs),
        pb::System::Linux => Some(System::Linux),
        pb::System::Ios => Some(System::Ios),
        pb::System::Unspecified => None,
    })
}
