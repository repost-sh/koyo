//! What a checkout changed and how its branch stands, as the person reads it.

use std::fmt::Display;

use crate::checkout::{Next, PullRequest, PullRequestState};

/// "1 file", or "3 files".
pub fn counted<Count: Copy + Display + PartialEq + From<u8>>(count: Count, thing: &str) -> String {
    if count == Count::from(1) {
        format!("1 {thing}")
    } else {
        format!("{count} {thing}s")
    }
}

/// How many files changed: "3 files", or that none did.
pub fn changes<Count: Copy + Display + PartialEq + From<u8>>(files: Count) -> String {
    if files == Count::from(0) {
        "No changes".to_owned()
    } else {
        counted(files, "file")
    }
}

/// How the branch stands where `next` is what can be done with it, for a client that says it
/// rather than does it.
pub fn stands(next: Next) -> String {
    match next {
        Next::Publish => "Not published yet".to_owned(),
        Next::Push(ahead) => format!("{} to push", counted(ahead, "commit")),
        Next::Pull(behind) => format!("{} to pull", counted(behind, "commit")),
        Next::Diverged { ahead, behind } => diverged(ahead, behind),
        Next::CreatePullRequest => "No pull request yet".to_owned(),
    }
}

/// A branch and its upstream that each have what the other hasn't.
pub fn diverged(ahead: u32, behind: u32) -> String {
    format!("{ahead} ahead, {behind} behind its upstream")
}

/// Which pull request it is: "#12 Fix login".
pub fn pull_request(pull: &PullRequest) -> String {
    format!("#{} {}", pull.number, pull.title)
}

/// Where a pull request stands.
pub fn pull_request_stands(state: PullRequestState) -> &'static str {
    match state {
        PullRequestState::Draft => "Draft",
        PullRequestState::Open => "Open",
        PullRequestState::Merged => "Merged",
        PullRequestState::Closed => "Closed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_is_said_as_one_and_none_as_no_changes() {
        assert_eq!(changes(0_u32), "No changes");
        assert_eq!(changes(1_u32), "1 file");
        assert_eq!(changes(3_u32), "3 files");
        assert_eq!(stands(Next::Push(1)), "1 commit to push");
        assert_eq!(stands(Next::Pull(3)), "3 commits to pull");
        let apart = Next::Diverged {
            ahead: 2,
            behind: 3,
        };
        assert_eq!(stands(apart), "2 ahead, 3 behind its upstream");
    }
}
