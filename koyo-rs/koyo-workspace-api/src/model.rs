//! The values the workspace service's calls take and give: the host's projects, their keys and
//! worktrees, what a new worktree starts from, what removing one would lose, and the host's facts.
//! Those a client or the service also keeps, or hands on as JSON, keep their serde form: camelCase,
//! a choice among kinds tagged by `kind`.

use std::fmt;
use std::path::PathBuf;

use koyo_chat_api::harness::Harness;
use koyo_pool_api::System;
use koyo_term_api::Status;
use serde::{Deserialize, Serialize};

use crate::cloud::Cloud;
use crate::container::ContainerState;
use crate::moves::{Moving, OfferedFile};

/// One of the host's projects: a repository, by its main checkout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub path: PathBuf,
    /// What it's known by on every host that holds it.
    pub key: Key,
    /// What it's called, which its worktrees' folder is named after too: the last part of a
    /// remote key's path; for a minted key, its folder's name less a bare repository's `.git`.
    pub name: String,
}

/// What a project is known by on every host that holds it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Key {
    /// Its repository's remote, normalised: `github.com/owner/repo`.
    Remote { remote: String },
    /// The key the host minted for it, as its repository has no remote, or only one that names
    /// a folder.
    Minted { id: String },
}

/// A checkout's id: minted by the host's workspace service the first time it lists the
/// checkout, and kept with the checkout, in its git folder, so it's the same on every listing
/// after, wherever git moves the checkout, until it's removed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorktreeId(pub String);

impl fmt::Display for WorktreeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A checkout of a project: its main checkout or a linked worktree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    pub id: WorktreeId,
    pub path: PathBuf,
    pub head: Head,
    /// The checkout the repository was cloned or initialized into, which git can't remove.
    pub main: bool,
    /// How many times it moved between hosts: of two hosts that list it while a move settles,
    /// the one that says more has it.
    pub moves: u32,
    /// Its move from this host, while there's one to say.
    pub moving: Option<Moving>,
    /// Its container, for a worktree in one on a server, from the first
    /// step of its making on; none for a folder.
    pub container: Option<ContainerState>,
}

/// What a checkout has checked out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Head {
    /// A branch, by its short name.
    Branch(String),
    /// A commit, by its full hash.
    Detached(String),
}

impl Head {
    /// The branch checked out, if one is.
    pub fn branch(&self) -> Option<&str> {
        match self {
            Head::Branch(branch) => Some(branch),
            Head::Detached(_) => None,
        }
    }
}

/// A branch of the repository, or a remote-tracking copy of one.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Ref {
    Local {
        branch: String,
    },
    /// `remote`'s `branch` as last fetched.
    Remote {
        remote: String,
        branch: String,
    },
}

impl Ref {
    /// The branch's name without its remote's.
    pub fn branch(&self) -> &str {
        match self {
            Ref::Local { branch } | Ref::Remote { branch, .. } => branch,
        }
    }
}

/// The short name git shows: `main`, or `origin/main`.
impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ref::Local { branch } => f.write_str(branch),
            Ref::Remote { remote, branch } => write!(f, "{remote}/{branch}"),
        }
    }
}

/// What the person's own new branches go under, as they set it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Prefix {
    /// The GitHub user the host's git config or GitHub CLI knows; nothing if neither does.
    GithubUser,
    /// This, trimmed; nothing when that leaves it empty.
    Custom {
        prefix: String,
    },
    None,
}

/// What a new worktree checks out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Start {
    /// A new branch from `base`, named after the worktree, under `prefix/` if given: the
    /// prefix `Client::branches` said.
    NewBranch { base: Ref, prefix: Option<String> },
    /// A branch that already exists. A remote one is checked out on a local branch of the same
    /// name: the one there is, else a new one tracking it.
    Existing { branch: Ref },
}

impl Start {
    /// The branch it starts from: a new branch's base, or the branch itself.
    pub fn base(&self) -> &Ref {
        match self {
            Start::NewBranch { base, .. } => base,
            Start::Existing { branch } => branch,
        }
    }
}

/// The host's projects, in order: as they're listed, and as a follow hears them each time one is
/// added or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Projects {
    pub projects: Vec<Project>,
}

/// A project's worktrees, as they're listed, and as a follow hears them each time they change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// The main checkout first, unless the repository is bare.
    pub worktrees: Vec<Worktree>,
    /// The GitHub user the person's own branches are prefixed with there, if one's known.
    pub user: Option<String>,
}

/// A project added, or there already, with its worktrees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub project: Project,
    pub worktrees: Vec<Worktree>,
    pub user: Option<String>,
}

/// What new worktrees of a project start from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bases {
    /// Local and remote-tracking branches, most recently committed to first.
    pub branches: Vec<Ref>,
    /// The branch new worktrees start from unless another is picked.
    pub default: Option<Ref>,
    /// What new branches go under, if anything.
    pub prefix: Option<String>,
    /// Those of `branches` whose tip has a project's environment, `.koyo/koyo.yml`, which a
    /// worktree in Cloud is made from, in the same order.
    pub environments: Vec<Ref>,
    /// The folder the host makes the project's new worktrees in, each in a folder of its own
    /// there.
    pub folder: PathBuf,
}

/// A worktree made whose base another host read, or one an environment is set up in: the
/// worktree, and the project of the host's it's in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedIn {
    pub project: Project,
    pub worktree: Worktree,
}

/// What a project is called on the host that sends its commits to another, and its remote's URL
/// there, which a repository made for it on the fetching host is given as `origin`; and who
/// commits there, whom a worktree's container commits as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sending {
    pub name: String,
    pub origin: Option<String>,
    pub identity: Option<Identity>,
}

/// Who commits, or wrote a commit: a name and an address, as git writes them on a commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub name: String,
    pub email: String,
}

/// Who a commit is by: who wrote it and who committed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub author: Identity,
    pub committer: Identity,
}

/// The files git ignores in a project's main checkout that a new worktree in Cloud offers to take
/// along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub files: Vec<OfferedFile>,
}

/// What removing a worktree would lose for good, as git said when it was asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Loss {
    /// What the worktree has checked out, read from the worktree itself.
    pub head: Head,
    /// The commit checked out.
    pub tip: String,
    /// Files with uncommitted changes, untracked files included.
    pub changes: Vec<String>,
    /// Ignored files and folders, which go with the worktree's folder.
    pub ignored: Vec<String>,
    /// Commits that no branch, remote branch or tag holds once the worktree is gone and, when it
    /// has one, its branch deleted. For a detached worktree they go with the worktree.
    pub unmerged: usize,
    /// Whether the branch was made along with its worktree, rather than checked out into it.
    pub made_here: bool,
}

/// A terminal of the host's that runs in a worktree, which removing the worktree stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terminal {
    /// What it's called: the title its program set, else what it runs
    /// (`TerminalRecord::display_title`).
    pub title: String,
    /// What its program is doing, as the terminal daemon tells, and what that came from that the
    /// status doesn't say: "output", "bell", or nothing.
    pub status: Status,
    pub reason: String,
    /// The harness whose CLI it runs as a chat, when it runs one.
    pub chat: Option<Harness>,
}

/// What removing a worktree would lose, and what runs in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inspected {
    pub loss: Loss,
    /// Its terminals, by name: none when the host runs no terminal daemon.
    pub terminals: Vec<Terminal>,
}

/// A worktree removed: it's gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    /// Why its branch stayed, when it was to go with it and couldn't.
    pub branch_kept: Option<String>,
}

/// The host's facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The user's home folder.
    pub home: PathBuf,
    /// The user's shell: `$SHELL`, else the system's user database's.
    pub shell: PathBuf,
    /// The folder Koyo keeps its data in, its daemons' folders among it.
    pub data_dir: PathBuf,
    /// The folder new worktrees go in, each project's in a folder of its own.
    pub worktrees_dir: PathBuf,
    /// Whether the host was told that folder (`Client::set_worktrees_dir`); it's the host's default
    /// otherwise.
    pub worktrees_dir_chosen: bool,
    /// Whether the host's daemons run as background jobs of a Mac with nobody logged in at its
    /// screen, as an enrolment over SSH leaves them then: after a restart the host is offline
    /// until someone logs in to it over SSH.
    pub waits_for_login: bool,
    /// The version of git the host has, as `git --version` gives it after `git version `:
    /// `2.47.3`, or `2.54.0 (Apple Git-157)` for Apple's; none where git isn't installed or
    /// doesn't run, as a Mac's doesn't without Apple's developer tools. A host without git takes
    /// no work: no worktree is made there and none arrives. Read as
    /// it's asked, so a git that Add Host, run again, installed is in the next answer.
    pub git: Option<String>,
    /// The host's system: `macOS` or `Linux`, the two Koyo runs on.
    pub system: System,
    /// Cloud on the host: Incus's version, Koyo's storage pool, and
    /// whether the host is ready for Cloud, as it is when it's asked.
    pub cloud: Cloud,
}
