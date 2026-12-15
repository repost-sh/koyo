//! What a test has the stand-in answer, call by call, each answer of its call's own type, and
//! what the stand-in remembers of each call it was asked, in the values the client asked it with.
//! A call the test gives no answer for is refused, as not for this stand-in.

use std::path::{Path, PathBuf};

use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{
    Added, Asked, Bases, Cloud, Copies, CreatedIn, EditorShow, Facts, Failure, Inspected, Key,
    Listing, Loss, MoveId, Offered, Prefix, Project, Ref, Removed, Signature, Start, WorktreeId,
};

/// A call the stand-in was asked, with what it was asked with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    ListProjects,
    FollowProjects,
    AddProject {
        path: PathBuf,
    },
    RemoveProject {
        project: PathBuf,
    },
    ListWorktrees {
        project: PathBuf,
    },
    FollowWorktrees {
        project: PathBuf,
    },
    ListBranches {
        project: PathBuf,
        prefix: Prefix,
    },
    InspectWorktree {
        project: PathBuf,
        worktree: WorktreeId,
    },
    RemoveWorktree {
        project: PathBuf,
        worktree: WorktreeId,
        loss: Loss,
        delete_branch: bool,
    },
    WorktreeCopies {
        project: PathBuf,
        worktree: WorktreeId,
    },
    CreateWorktreeFrom {
        key: Key,
        name: String,
        start: Start,
        from: DeviceId,
        files: Vec<String>,
    },
    OfferedFiles {
        project: PathBuf,
    },
    RestartContainer {
        project: PathBuf,
        worktree: WorktreeId,
    },
    TryContainerAgain {
        project: PathBuf,
        worktree: WorktreeId,
    },
    SetUpEnvironment {
        key: Key,
        base: Ref,
        from: DeviceId,
        files: Vec<String>,
    },
    FollowEnvironment {
        project: PathBuf,
        worktree: WorktreeId,
    },
    SaveEnvironment {
        project: PathBuf,
        worktree: WorktreeId,
        to: DeviceId,
        by: Signature,
    },
    HostFacts,
    FollowCloud,
    PrepareCloud,
    AskMove {
        project: PathBuf,
        worktree: WorktreeId,
    },
    StartMove {
        project: PathBuf,
        worktree: WorktreeId,
        to: DeviceId,
        files: Vec<String>,
    },
    CancelMove {
        project: PathBuf,
        worktree: WorktreeId,
    },
    DiscardParkedChanges {
        key: Key,
        worktree: WorktreeId,
    },
    FollowEditor {
        project: PathBuf,
        worktree: WorktreeId,
    },
    ShowInEditor {
        project: PathBuf,
        worktree: WorktreeId,
        show: EditorShow,
    },
}

/// How the stand-in answers a call it takes.
pub(crate) type Answer<T> = Result<T, Failure>;

/// A worktree of a project, as a call names it: the project's main checkout, and its id.
pub(crate) type Of<'a> = (&'a Path, &'a WorktreeId);

/// The answer of a call that names nothing.
type Now<T> = Option<Box<dyn Fn() -> Answer<T> + Send + Sync>>;
/// The answer of a call that names a project by its main checkout.
type ByProject<T> = Option<Box<dyn Fn(&Path) -> Answer<T> + Send + Sync>>;
/// The answer of a call that names a worktree.
pub(crate) type ByWorktree<T> = Option<Box<dyn Fn(Of<'_>) -> Answer<T> + Send + Sync>>;
type Branches = Option<Box<dyn Fn(&Path, &Prefix) -> Answer<Bases> + Send + Sync>>;
type Removing = Option<Box<dyn Fn(Of<'_>, &Loss, bool) -> Answer<Removed> + Send + Sync>>;
type MakingFrom =
    Option<Box<dyn Fn(&Key, &str, &Start, DeviceId) -> Answer<CreatedIn> + Send + Sync>>;
type SettingUp = Option<Box<dyn Fn(&Key, &Ref, DeviceId) -> Answer<CreatedIn> + Send + Sync>>;
type Saving = Option<Box<dyn Fn(Of<'_>, DeviceId, &Signature) -> Answer<()> + Send + Sync>>;
type Starting = Option<Box<dyn Fn(Of<'_>, DeviceId) -> Answer<MoveId> + Send + Sync>>;
type Discarding = Option<Box<dyn Fn(&Key, &WorktreeId) -> Answer<()> + Send + Sync>>;

/// How the stand-in answers each call a test has it take: the host's projects listed and
/// followed alike, as a project's worktrees are; Cloud as its follow first says it. A test sets
/// what it answers over another's with `..`.
#[derive(Default)]
pub(crate) struct Answers {
    pub projects: Now<Vec<Project>>,
    pub add_project: ByProject<Added>,
    pub remove_project: ByProject<()>,
    pub worktrees: ByProject<Listing>,
    pub branches: Branches,
    pub inspect_worktree: ByWorktree<Inspected>,
    pub remove_worktree: Removing,
    pub worktree_copies: ByWorktree<Copies>,
    pub create_worktree_from: MakingFrom,
    pub offered_files: ByProject<Offered>,
    pub restart_container: ByWorktree<()>,
    pub try_container_again: ByWorktree<()>,
    pub set_up_environment: SettingUp,
    pub follow_environment: ByWorktree<()>,
    pub save_environment: Saving,
    pub facts: Now<Facts>,
    pub cloud: Now<Cloud>,
    pub prepare_cloud: Now<()>,
    pub ask_move: ByWorktree<Asked>,
    pub start_move: Starting,
    pub cancel_move: ByWorktree<()>,
    pub discard_parked_changes: Discarding,
}
