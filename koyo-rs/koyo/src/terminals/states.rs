//! What the daemon says of every terminal, its record kept from the daemon's list and its events:
//! the status the tabs' dots and the sidebar's counts show, and who holds each terminal, which the
//! terminal tab's controller chip shows (`docs/terminals.md` 7.4, 9). Each terminal is kept as
//! of a version, its daemon's: an event is taken in only when it's after it, so one heard late,
//! after a list that has it already, changes nothing. Whether it's caught up: a list the daemon
//! gave on the connection that's open now, with every event since, from which alone the window
//! may decide a terminal is gone (`docs/remote.md` 6.3).

use std::collections::HashMap;
use std::path::Path;

use koyo_term_control::{Event, EventKind, Handle, Status, TerminalRecord};

/// What an event changed of what the window shows of the terminals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Nothing shown: a status said again.
    Nothing,
    /// The terminal's tab and the bar over its pane: its status, who holds it, or its title.
    Terminal,
    /// A checkout's counts too: a terminal came or went, or began or stopped waiting.
    Counts,
}

#[derive(Default)]
pub struct States {
    by_handle: HashMap<Handle, TerminalRecord>,
    /// Started over from a list on the connection open now, which hasn't ended since.
    caught_up: bool,
}

impl States {
    pub fn get(&self, handle: &Handle) -> Option<&TerminalRecord> {
        self.by_handle.get(handle)
    }

    /// What a view learned of its terminal opening or attaching, unless what's kept is later.
    pub fn upsert(&mut self, record: &TerminalRecord) {
        let kept = self.by_handle.get(&record.handle);
        if kept.is_none_or(|kept| kept.version <= record.version) {
            self.by_handle.insert(record.handle.clone(), record.clone());
        }
    }

    /// Starts over from the daemon's list, given on the connection open now: caught up.
    pub fn reset(&mut self, records: impl IntoIterator<Item = TerminalRecord>) {
        let records = records.into_iter();
        self.by_handle = records.map(|record| (record.handle.clone(), record)).collect();
        self.caught_up = true;
    }

    /// The connection the list was given on ended: what's kept may have missed events until
    /// the next list.
    pub fn fell_behind(&mut self) {
        self.caught_up = false;
    }

    /// Whether these are the daemon's terminals as they are now: a list given on the open
    /// connection, and every event since. Only then may a terminal not among them be taken
    /// as gone.
    pub fn caught_up(&self) -> bool {
        self.caught_up
    }

    /// Takes in what the daemon said, when it's after what's kept of its terminal
    /// (`TerminalRecord::take_in`): a terminal that opened is kept, one that closed let go. What
    /// it changed of what the window shows.
    pub fn apply(&mut self, event: &Event) -> Change {
        let Some(kept) = self.by_handle.get_mut(&event.handle) else {
            let EventKind::Opened { terminal } = &event.kind else {
                return Change::Nothing;
            };
            self.by_handle.insert(event.handle.clone(), (**terminal).clone());
            return Change::Counts;
        };
        let (waited, before) = (waits(kept.status), shown(kept));
        if !kept.take_in(event) {
            return Change::Nothing;
        }
        let (waiting, now) = (waits(kept.status), shown(kept));
        match &event.kind {
            EventKind::Opened { .. } => Change::Counts,
            EventKind::Closed => {
                self.by_handle.remove(&event.handle);
                Change::Counts
            }
            EventKind::Control { .. } => Change::Terminal,
            _ if waited != waiting => Change::Counts,
            _ if before != now => Change::Terminal,
            _ => Change::Nothing,
        }
    }

    /// Whether any of the terminals runs, or ran, the chat `chat` in its provider's own CLI.
    pub fn has_chat(&self, chat: &str) -> bool {
        (self.by_handle.values()).any(|record| record.chat.as_ref().is_some_and(|it| it.id == chat))
    }

    /// The terminals of the checkout at `worktree`, by title.
    pub fn of_worktree(&self, worktree: &Path) -> Vec<&TerminalRecord> {
        let mut terminals: Vec<&TerminalRecord> =
            (self.by_handle.values()).filter(|record| checkout(record) == Some(worktree)).collect();
        terminals.sort_by(|a, b| a.display_title().cmp(b.display_title()));
        terminals
    }

    /// The shells and programs of the checkout at `worktree`, by title: its terminals, but
    /// those that draw a chat's CLI, which are its chats'.
    pub fn shells_of(&self, worktree: &Path) -> Vec<&TerminalRecord> {
        let mut shells = self.of_worktree(worktree);
        shells.retain(|record| record.chat.is_none());
        shells
    }

    /// How many terminals the checkout at `worktree` has, its chats' aside.
    pub fn count_in(&self, worktree: &Path) -> usize {
        self.shells_of(worktree).len()
    }

    /// How many terminals of the checkout at `worktree` wait for the person, its chats' aside.
    pub fn needing_input(&self, worktree: &Path) -> usize {
        let shells = self.shells_of(worktree);
        shells.iter().filter(|record| waits(record.status)).count()
    }
}

/// What the window shows of `terminal`, who holds it aside: what it's called, and its status and
/// why.
fn shown(terminal: &TerminalRecord) -> (String, Status, String) {
    let title = terminal.display_title().to_owned();
    (title, terminal.status, terminal.status_reason.clone())
}

/// The checkout `terminal` was opened on, by its folder on its host, when it was on one.
pub fn checkout(terminal: &TerminalRecord) -> Option<&Path> {
    terminal.worktree.as_ref().map(|worktree| worktree.path.as_path())
}

/// Whether a terminal at `status` waits for the person.
pub fn waits(status: Status) -> bool {
    status == Status::NeedsInput
}

/// Of several statuses, the one a tab's dot shows: what needs the person first, then what's
/// busy, then what's waiting, then what ended.
pub fn most_urgent(statuses: impl IntoIterator<Item = Status>) -> Option<Status> {
    let rank = |status: &Status| match status {
        Status::NeedsInput => 4,
        Status::Running => 3,
        Status::Prompt | Status::Quiet => 2,
        Status::Exited => 1,
        Status::Unknown => 0,
    };
    statuses.into_iter().max_by_key(rank)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{next_version, status_event, terminal_record};

    #[test]
    fn a_tab_shows_what_needs_the_person_before_what_runs() {
        use Status::{Exited, NeedsInput, Prompt, Running};
        assert_eq!(most_urgent([Prompt, NeedsInput, Running]), Some(NeedsInput));
        assert_eq!(most_urgent([Exited, Prompt]), Some(Prompt));
        assert_eq!(most_urgent([Exited, Running]), Some(Running));
        assert_eq!(most_urgent([]), None);
    }

    #[test]
    fn the_states_are_caught_up_from_a_list_until_its_connection_ends() {
        let mut states = States::default();
        assert!(!states.caught_up(), "nothing listed yet");
        let record = terminal_record("zsh", "/w", Status::Prompt, "");
        states.upsert(&record);
        assert!(!states.caught_up(), "a view's word isn't the list");
        states.reset([record.clone()]);
        assert!(states.caught_up());
        states.fell_behind();
        assert!(!states.caught_up(), "the connection ended");
        assert!(states.get(&record.handle).is_some(), "what was heard is kept");
        states.reset(Vec::new());
        assert!(states.caught_up());
    }

    /// A list has each terminal as of its daemon's version: an event of it heard late, from
    /// before the list, changes nothing, and one from after it is taken in.
    #[test]
    fn an_event_from_before_the_list_changes_nothing() {
        let mut states = States::default();
        let mut record = terminal_record("zsh", "/w/feat", Status::Prompt, "");
        record.version = 10;
        states.reset([record.clone()]);
        let said = |version, kind| Event {
            handle: record.handle.clone(),
            version,
            kind,
        };
        let running = |version| {
            let reason = "make".to_owned();
            let kind = EventKind::Status {
                status: Status::Running,
                reason,
                progress: None,
            };
            said(version, kind)
        };
        let kept = |states: &States| states.get(&record.handle).map(|record| record.status);
        assert_eq!(states.apply(&running(9)), Change::Nothing, "from before the list");
        assert_eq!(kept(&states), Some(Status::Prompt));
        let reopened = Box::new(TerminalRecord {
            version: 8,
            ..terminal_record("zsh", "/w/feat", Status::Running, "started")
        });
        let opened = said(8, EventKind::Opened { terminal: reopened });
        assert_eq!(states.apply(&opened), Change::Nothing, "opened before the list");
        assert_eq!(states.apply(&running(11)), Change::Terminal, "after the list");
        assert_eq!(kept(&states), Some(Status::Running));
        assert_eq!(states.apply(&said(12, EventKind::Closed)), Change::Counts);
        assert_eq!(kept(&states), None);
    }

    #[test]
    fn events_of_terminals_not_listed_change_nothing() {
        let mut states = States::default();
        let event = Event {
            handle: Handle("term_unknown".into()),
            version: next_version(),
            kind: EventKind::Closed,
        };
        assert_eq!(states.apply(&event), Change::Nothing);
    }

    #[test]
    fn a_status_said_again_changes_nothing_and_waiting_changes_the_counts() {
        let mut states = States::default();
        states.reset([terminal_record("zsh", "/w/feat", Status::Prompt, "")]);
        let mut told = |status, reason| states.apply(&status_event("zsh", status, reason));
        assert_eq!(told(Status::Prompt, ""), Change::Nothing);
        assert_eq!(told(Status::Running, "output"), Change::Terminal);
        assert_eq!(told(Status::NeedsInput, "bell"), Change::Counts);
        assert_eq!(told(Status::Prompt, ""), Change::Counts);
    }

    /// A terminal is called what it runs until its program sets a title, then that title, and
    /// what it runs again once the title is taken away; a title said again, as a program that
    /// sets its title over and over has it, changes nothing.
    #[test]
    fn a_terminal_is_called_its_title_else_what_it_runs() {
        let mut states = States::default();
        let record = terminal_record("zsh", "/w/feat", Status::Prompt, "");
        states.reset([record.clone()]);
        let title = |states: &States| states.get(&record.handle).unwrap().display_title().to_owned();
        assert_eq!(title(&states), "zsh");
        let titled = |title: Option<&str>| Event {
            handle: record.handle.clone(),
            version: next_version(),
            kind: EventKind::Title {
                title: title.map(str::to_owned),
            },
        };
        assert_eq!(states.apply(&titled(Some("vim notes.md"))), Change::Terminal);
        let again = states.apply(&titled(Some("vim notes.md")));
        assert_eq!(again, Change::Nothing, "the same title said again");
        assert_eq!(title(&states), "vim notes.md");
        assert_eq!(states.apply(&titled(None)), Change::Terminal);
        assert_eq!(title(&states), "zsh", "its title gone, what it runs");
    }

    #[test]
    fn a_checkouts_terminals_are_its_own_by_title_and_go_as_they_close() {
        use std::collections::BTreeMap;

        use koyo_term_control::{Account, Actor, Control, Size, WorktreeRef};

        let record = |runs: &str, worktree: &str| TerminalRecord {
            handle: Handle::generate(),
            worktree: Some(WorktreeRef {
                path: worktree.into(),
                repo_main: "/w/main".into(),
                branch: None,
            }),
            title: None,
            cwd: worktree.into(),
            runs_in: worktree.into(),
            command: vec![],
            env: BTreeMap::new(),
            account: Account::InUse,
            size: Size::default(),
            created_ms: 1,
            created_by: Actor::system(),
            incarnation: 1,
            pid: Some(42),
            exit: None,
            status: Status::Prompt,
            status_reason: String::new(),
            last_exit: None,
            progress: None,
            control: Control::default(),
            attached_clients: 1,
            last_output_ms: 1,
            pinned: None,
            chat: None,
            runs: runs.into(),
            process: None,
            close_after_exit: koyo_term_control::CloseAfterExit::Never,
            version: 0,
        };
        let (server, shell) = (record("server", "/w/feat"), record("shell", "/w/feat"));
        let mut states = States::default();
        states.reset([shell, server.clone(), record("other", "/w/main")]);
        let names = |states: &States| -> Vec<String> {
            (states.of_worktree(Path::new("/w/feat")).into_iter())
                .map(|record| record.display_title().to_owned())
                .collect()
        };
        assert_eq!(names(&states), ["server", "shell"]);
        let closed = Event {
            handle: server.handle,
            version: next_version(),
            kind: EventKind::Closed,
        };
        assert_eq!(states.apply(&closed), Change::Counts);
        assert_eq!(names(&states), ["shell"]);
        assert!(states.of_worktree(Path::new("/w/none")).is_empty());
    }
}
