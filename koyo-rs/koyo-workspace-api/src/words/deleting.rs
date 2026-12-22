//! What deleting a worktree loses and does, as the person reads it before anything is deleted
//! (`docs/hosts.md` 6.5): the uncommitted changes, the commits on no branch, the ignored files,
//! the terminals that stop, and the copies parked on the pool's other hosts that go too; and
//! whether its branch goes along unless the person says otherwise. The Mac's Delete and the
//! phone's say the same.

use koyo_pool_api::DeviceId;

use super::Named;
use crate::model::{Head, Loss, Terminal};
use crate::moves::Copies;

/// How many changed files are named before the rest are summed up.
pub const LISTED_CHANGES: usize = 6;
/// How many ignored files and folders are named.
pub const LISTED_IGNORED: usize = 3;

/// Whether the branch goes along unless the person says otherwise: only when nothing goes with
/// it, a branch made with the worktree whose every commit another branch holds.
pub fn deletes_branch(loss: &Loss) -> bool {
    loss.made_here && loss.unmerged == 0
}

/// The commits that go with the worktree itself, which only a detached one has.
pub fn lost_commits(loss: &Loss) -> usize {
    match loss.head {
        Head::Detached(_) => loss.unmerged,
        Head::Branch(_) => 0,
    }
}

/// What's said under **Delete branch**, the toggle that takes the worktree's branch along, of
/// the branch as `loss` says it, and whether it warns: "Every commit on it is on another branch
/// too.", "It was here before the worktree.", "Its last commit is on no other branch." (warns),
/// "3 of its commits are on no other branch." (warns).
pub fn branch_note(loss: &Loss) -> (String, bool) {
    match (loss.unmerged, loss.made_here) {
        (0, true) => ("Every commit on it is on another branch too.".to_owned(), false),
        (0, false) => ("It was here before the worktree.".to_owned(), false),
        (1, _) => ("Its last commit is on no other branch.".to_owned(), true),
        (count, _) => (format!("{count} of its commits are on no other branch."), true),
    }
}

/// What it says of the uncommitted changes: "Nothing uncommitted is lost.", or "3 uncommitted
/// changes are lost", above the files named ([`listed_changes`]).
pub fn changes(loss: &Loss) -> String {
    match loss.changes.len() {
        0 => "Nothing uncommitted is lost.".to_owned(),
        1 => "1 uncommitted change is lost".to_owned(),
        count => format!("{count} uncommitted changes are lost"),
    }
}

/// The changed files named, the first [`LISTED_CHANGES`].
pub fn listed_changes(loss: &Loss) -> &[String] {
    &loss.changes[..loss.changes.len().min(LISTED_CHANGES)]
}

/// What sums up the changed files not named: "and 4 more".
pub fn unlisted_changes(loss: &Loss) -> Option<String> {
    let unlisted = loss.changes.len() - listed_changes(loss).len();
    (unlisted > 0).then(|| format!("and {unlisted} more"))
}

/// What it says of the commits on no branch that go with a detached worktree: "1 commit on no
/// branch is lost".
pub fn commits(loss: &Loss) -> Option<String> {
    match lost_commits(loss) {
        0 => None,
        1 => Some("1 commit on no branch is lost".to_owned()),
        count => Some(format!("{count} commits on no branch are lost")),
    }
}

/// What it says of the ignored files that go with the folder, which git's status leaves out:
/// "Ignored files go too: target, `.env`, `node_modules` and 2 more".
pub fn ignored(loss: &Loss) -> Option<String> {
    let ignored = &loss.ignored;
    if ignored.is_empty() {
        return None;
    }
    let mut names = (ignored.iter().take(LISTED_IGNORED))
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if ignored.len() > LISTED_IGNORED {
        names = format!("{names} and {} more", ignored.len() - LISTED_IGNORED);
    }
    Some(format!("Ignored files go too: {names}"))
}

/// A terminal that runs in the worktree, as it's named among those that stop, by its title:
/// "pnpm dev (running)", "web (running, output)", a chat's by its harness's name, "Claude Code
/// (running)".
pub fn terminal(terminal: &Terminal) -> String {
    let name: &str = terminal.chat.map_or(&terminal.title, |harness| harness.name());
    let status = terminal.status.words();
    if terminal.reason.is_empty() {
        format!("{name} ({status})")
    } else {
        format!("{name} ({status}, {})", terminal.reason)
    }
}

/// What it says of the terminals that stop, each named as [`terminal`] names it: "Its terminal
/// stops: pnpm dev (running)", "Its 2 terminals stop: pnpm dev (running), zsh (at the prompt)".
pub fn terminals(each: &[Terminal]) -> Option<String> {
    let names = each.iter().map(terminal).collect::<Vec<_>>().join(", ");
    match each.len() {
        0 => None,
        1 => Some(format!("Its terminal stops: {names}")),
        count => Some(format!("Its {count} terminals stop: {names}")),
    }
}

/// What it says of the worktree's copies parked on the pool's other hosts, each host as `named`
/// names it: "Its copies on this Mac and mini go too.", and "mini is offline. Its copy goes when
/// it's back."
pub fn copies(copies: &Copies, named: impl Fn(&DeviceId) -> Named) -> Vec<String> {
    let mut lines = Vec::new();
    let parked: Vec<Named> = copies.parked.iter().map(&named).collect();
    match parked.as_slice() {
        [] => {}
        [_] => lines.push(format!("Its copy on {} goes too.", listed(&parked, false))),
        _ => lines.push(format!("Its copies on {} go too.", listed(&parked, false))),
    }
    let owed: Vec<Named> = copies.owed.iter().map(&named).collect();
    match owed.as_slice() {
        [] => {}
        [_] => lines.push(format!(
            "{} is offline. Its copy goes when it's back.",
            listed(&owed, true)
        )),
        _ => lines.push(format!(
            "{} are offline. Their copies go when they're back.",
            listed(&owed, true)
        )),
    }
    lines
}

/// `names` one after the other, the last after "and", at a sentence's start when `starting`:
/// "this Mac, mini and buildbox".
fn listed(names: &[Named], starting: bool) -> String {
    let said: Vec<&str> = (names.iter().enumerate())
        .map(|(at, name)| match at {
            0 if starting => name.starting.as_str(),
            _ => name.within.as_str(),
        })
        .collect();
    match said.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
