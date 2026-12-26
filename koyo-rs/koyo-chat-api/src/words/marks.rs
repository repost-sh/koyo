//! What the rows that say what became of a run say (`docs/chat.md` 5.3): a compaction, a notice
//! of a kind this build doesn't know, a failure, a stop, the files a run changed and its work
//! folded away, a request this build can't show, and the line under a subagent's name. The app's
//! timeline and the phone's say them alike.

use super::{subagent_used, worked_for};
use crate::model::{Compaction, Failure, FileChange, ItemStatus, Run, Stop, StoppedBy, Subagent};
use crate::requests::Request;

/// What an item of a kind this build doesn't know says.
pub const UNKNOWN_ITEM: &str = "This takes a newer version of Koyo to show.";
/// What a request of a kind this build doesn't know says.
pub const UNKNOWN_REQUEST: &str = "Something this version of Koyo can't show";
/// What a subagent working says before it says what it's doing.
pub const WORKING: &str = "Working";

/// A compaction, while it runs and once it's done.
pub fn compaction_line(compaction: &Compaction, status: ItemStatus) -> String {
    if status == ItemStatus::Running {
        "Compacting context".to_owned()
    } else {
        super::compacted(compaction)
    }
}

/// Why a response failed, as far as its run says.
pub fn failure_line(failure: Option<&Failure>) -> String {
    failure.map_or_else(|| "This response failed.".to_owned(), super::failed)
}

/// Who stopped a response.
pub fn stopped_line(stop: Option<&Stop>) -> &'static str {
    if stop.is_some_and(|stop| stop.by == StoppedBy::Host) {
        "This response was interrupted"
    } else {
        "You stopped this response"
    }
}

/// What marks where what a person hasn't read starts.
pub fn unread_line(count: usize) -> String {
    if count == 1 {
        "1 unread message".to_owned()
    } else {
        format!("{count} unread messages")
    }
}

/// How many files a run changed: "3 files changed".
pub fn files_line(files: &[FileChange]) -> String {
    let count = files.len();
    let noun = if count == 1 { "file" } else { "files" };
    format!("{count} {noun} changed")
}

/// The line a settled run's work is folded behind: "Worked for 41s", or "Worked" when its
/// times don't say.
pub fn fold_line(run: &Run, requests: &[Request]) -> String {
    worked_for(run, requests)
        .map_or_else(|| "Worked".to_owned(), |took| format!("Worked for {took}"))
}

/// The line under a subagent's name: what it's doing and what it's used while it works, the
/// first line of what it said once it's done, if it said anything.
pub fn subagent_detail(status: ItemStatus, agent: &Subagent) -> Option<String> {
    if status.is_open() {
        let doing = agent.progress.clone().unwrap_or_else(|| WORKING.to_owned());
        let used = agent.usage.as_ref().map(subagent_used);
        Some(used.map_or_else(|| doing.clone(), |used| format!("{doing} · {used}")))
    } else {
        let said = agent.summary.as_deref()?;
        let line = said.lines().find(|line| !line.trim().is_empty())?;
        Some(line.trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_that_changed_one_file_says_so_in_the_singular() {
        let file = |path: &str| FileChange {
            path: path.to_owned(),
            added: 1,
            removed: 0,
        };
        assert_eq!(files_line(&[file("a")]), "1 file changed");
        assert_eq!(files_line(&[file("a"), file("b")]), "2 files changed");
    }

    #[test]
    fn a_subagent_says_what_it_does_while_working_and_its_first_line_once_done() {
        let agent = Subagent {
            description: "Read the docs".to_owned(),
            agent_type: None,
            summary: Some("\n  Found it.\nMore".to_owned()),
            thread_id: None,
            progress: None,
            usage: None,
            started_at: None,
            ended_at: None,
        };
        assert_eq!(
            subagent_detail(ItemStatus::Running, &agent).as_deref(),
            Some(WORKING)
        );
        assert_eq!(
            subagent_detail(ItemStatus::Completed, &agent).as_deref(),
            Some("Found it.")
        );
    }
}
