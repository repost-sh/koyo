//! The terminals of each host followed, each with what goes on in it (`docs/activity.md`): of one
//! that runs a chat in its provider's own CLI, what the CLI last said to the host's agent host;
//! of any other, whether it waits for the person. Listed again whenever one opens, closes or is
//! renamed there, and handed on as one's status changes or a CLI says something new.

use std::collections::HashMap;
use std::sync::Arc;

use koyo_chat_api::activity::Activity;
use koyo_chat_api::cli::CliChatSummary;
use koyo_pool_api::DeviceId;
use koyo_term_api::{Event, EventKind, Status, TerminalRecord, TerminalSummary};
use parking_lot::Mutex;

use crate::error::PhoneError;
use crate::shared::Shared;
use crate::terminals;
use crate::update::{ListedTerminal, Update};

/// What each host last said of its terminals.
#[derive(Default)]
pub struct Terminals {
    hosts: Mutex<HashMap<DeviceId, OnHost>>,
}

#[derive(Default)]
struct OnHost {
    /// Its terminals, once they're followed.
    followed: Option<Vec<TerminalSummary>>,
    /// What the chats in their provider's own CLI last said, by the chat's id.
    cli: HashMap<String, CliChatSummary>,
}

impl OnHost {
    /// Its terminals as they're handed on, once they're followed.
    fn listed(&self) -> Option<Vec<ListedTerminal>> {
        let listed = |summary: &TerminalSummary| ListedTerminal {
            activity: self.activity(&summary.record),
            summary: summary.clone(),
        };
        Some(self.followed.as_ref()?.iter().map(listed).collect())
    }

    /// What goes on in `terminal`. The daemon can only guess at what a CLI does, so a chat's
    /// terminal says what its CLI does, for as long as it runs.
    fn activity(&self, terminal: &TerminalRecord) -> Activity {
        match &terminal.chat {
            Some(chat) => (self.cli.get(&chat.id))
                .filter(|_| terminal.status != Status::Exited)
                .map_or_else(Activity::default, Activity::of_cli),
            None => Activity::default().with_waiting(terminal.status == Status::NeedsInput),
        }
    }

    /// Takes in the status `event` says its terminal has now; whether that changed it.
    fn took_status(&mut self, event: &Event) -> bool {
        let EventKind::Status { status, reason, .. } = &event.kind else {
            return false;
        };
        let record = (self.followed.iter_mut().flatten())
            .map(|terminal| &mut terminal.record)
            .find(|record| record.handle == event.handle);
        let Some(record) = record else {
            return false;
        };
        if (record.status, &record.status_reason) == (*status, reason) {
            return false;
        }
        record.status = *status;
        reason.clone_into(&mut record.status_reason);
        true
    }
}

impl Terminals {
    /// Forgets `host`'s terminals: it was removed.
    pub fn forget(&self, host: &DeviceId) {
        self.hosts.lock().remove(host);
    }

    fn follows(&self, host: &DeviceId) -> bool {
        (self.hosts.lock().get(host)).is_some_and(|on_host| on_host.followed.is_some())
    }
}

/// Changes what's kept of `host`'s terminals, and hands them on if `change` says they changed and
/// they're followed.
fn change(shared: &Shared, host: DeviceId, change: impl FnOnce(&mut OnHost) -> bool) {
    let mut hosts = shared.lists.terminals.hosts.lock();
    let on_host = hosts.entry(host).or_default();
    if change(on_host)
        && let Some(terminals) = on_host.listed()
    {
        shared.feed.update(Update::Terminals { host, terminals });
    }
}

/// `host`'s terminals, followed from now on.
pub fn follow(shared: &Arc<Shared>, host: DeviceId) -> Result<Vec<ListedTerminal>, PhoneError> {
    let listed = terminals::list(shared, host)?;
    let mut hosts = shared.lists.terminals.hosts.lock();
    let on_host = hosts.entry(host).or_default();
    on_host.followed = Some(listed);
    Ok(on_host.listed().unwrap_or_default())
}

/// Whether a terminal event changes which terminals a list shows, or what they're called.
/// Terminal window title changes (`EventKind::Title`) are ignored so CLI spinner ticks never
/// trigger relist RPCs or redundant list updates.
fn lists_change(event: &EventKind) -> bool {
    matches!(
        event,
        EventKind::Opened { .. } | EventKind::Closed | EventKind::Renamed { .. }
    )
}

/// Takes in what `host`'s terminal daemon says of a terminal: the terminals are listed again when
/// the list changed, and handed on when one's status did.
pub fn heard(shared: &Arc<Shared>, host: DeviceId, event: &Event) {
    if lists_change(&event.kind) {
        relist(shared, host);
    } else {
        change(shared, host, |on_host| on_host.took_status(event));
    }
}

/// Lists `host`'s terminals again and hands them on, if they're followed.
pub fn relist(shared: &Arc<Shared>, host: DeviceId) {
    if !shared.lists.terminals.follows(&host) {
        return;
    }
    match terminals::list(shared, host) {
        Ok(listed) => change(shared, host, |on_host| {
            on_host.followed = Some(listed);
            true
        }),
        Err(error) => log::debug!("couldn't list {host}'s terminals again: {error}"),
    }
}

/// A chat in its provider's own CLI on `host` says `summary` of itself.
pub fn cli_said(shared: &Shared, host: DeviceId, summary: CliChatSummary) {
    change(shared, host, |on_host| {
        if on_host.cli.get(&summary.chat.0) == Some(&summary) {
            return false;
        }
        on_host.cli.insert(summary.chat.0.clone(), summary);
        true
    });
}

/// `host`'s agent host can't be heard any more: what its CLIs said is forgotten, and told again
/// once its chats are watched again.
pub fn cli_unheard(shared: &Shared, host: DeviceId) {
    change(shared, host, |on_host| {
        let said = !on_host.cli.is_empty();
        on_host.cli.clear();
        said
    });
}

#[cfg(test)]
mod tests;
