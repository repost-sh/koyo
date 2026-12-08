//! The sidebar on a lane (RA-E): one list of projects, whichever hosts hold them, the project the
//! other host holds among them, as a person there added it (`docs/hosts.md` H1); a worktree made
//! and deleted there; the other host away and back; and all of it there again in the next run.

use crate::remote_access::{Shown, remote_access};
use crate::visual::lane::{Lane, Ran, Step};

/// RA-E-01: with the other host joined, the sidebar is one list of projects, under no host's
/// name (`docs/hosts.md` 3.1).
pub fn joined(lane: &mut Lane, _: &Step) -> Ran {
    lane.member()?;
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    Ok(format!("{} joined; the sidebar one list of {} rows", lane.plan.host, words.len()))
}

/// RA-E-02: before any host joins, the sidebar is one list of projects.
pub fn alone(lane: &mut Lane, _: &Step) -> Ran {
    lane.until("remote access read, and its devices if it's on", |drawn| {
        Ok(drawn.cx.read(|cx| match remote_access(cx).read(cx).shown() {
            Shown::Off | Shown::Unknown(_) => true,
            Shown::On { members, .. } => members.is_some(),
            Shown::Reading => false,
        }))
    })?;
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    Ok(format!("one list of {} rows", words.len()))
}
