//! The terminals of each host followed, each with what goes on in it (`docs/activity.md`): of one
//! that runs a chat in its provider's own CLI, what the CLI last said to the host's agent host;
//! of any other, whether it waits for the person. Listed as their keeper asks for them
//! (`follows`), and kept from then on by what its daemon says of them, each event
//! taken in when it's after what's kept of its terminal (`TerminalRecord::take_in`), those heard
//! while a list is under way again once it lands. The home is made again as one opens or closes,
//! or what it shows of one changes, its status or what it's called, or a CLI says something new;
//! each host's with a revision that moves as they change (`answered`), which the home takes them
//! by.

use std::collections::HashMap;
use std::sync::Arc;

use koyo_chat_api::activity::Activity;
use koyo_chat_api::cli::CliChatSummary;
use koyo_pool_api::DeviceId;
use koyo_term_api::{Event, EventKind, Status, TerminalRecord, TerminalSummary};
use parking_lot::Mutex;

use crate::answered::Answered;
use crate::error::PhoneError;
use crate::shared::Shared;
use crate::terminals;
use crate::update::ListedTerminal;

/// What each host last said of its terminals.
#[derive(Default)]
pub struct Terminals {
    hosts: Mutex<OnHosts>,
}

#[derive(Default)]
struct OnHosts {
    /// Each host's terminals, as last told, once they were.
    listed: Answered<Vec<Arc<ListedTerminal>>>,
    /// What else each host said of them.
    said: HashMap<DeviceId, Said>,
}

/// What a host said of its terminals beside the list of them.
#[derive(Default)]
struct Said {
    /// What its daemon said while a list is under way, taken in again once it lands; none while
    /// none is.
    since: Option<Vec<Event>>,
    /// What the chats in their provider's own CLI last said, by the chat's id.
    cli: HashMap<String, CliChatSummary>,
}

impl Said {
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

    /// `summary` as it's listed.
    fn listed(&self, summary: TerminalSummary) -> Arc<ListedTerminal> {
        let activity = self.activity(&summary.record);
        Arc::new(ListedTerminal::new(summary, activity))
    }

    /// Takes in what `event` says of its terminal among `terminals`, when it's after what's kept
    /// of it: one opened is kept, one closed let go: whether that changed what the home shows.
    fn took(&self, terminals: &mut Vec<Arc<ListedTerminal>>, event: &Event) -> bool {
        let at = (terminals.iter())
            .position(|terminal| terminal.summary.record.handle == event.handle);
        match (&event.kind, at) {
            (EventKind::Opened { terminal }, None) => {
                terminals.push(self.listed(TerminalSummary {
                    record: (**terminal).clone(),
                    preview: String::new(),
                }));
                true
            }
            (_, None) => false,
            (EventKind::Closed, Some(at))
                if event.version > terminals[at].summary.record.version =>
            {
                terminals.remove(at);
                true
            }
            (_, Some(at)) => {
                let mut summary = terminals[at].summary.clone();
                if !summary.record.take_in(event) {
                    return false;
                }
                let told = self.listed(summary);
                let changed = shown(&told) != shown(&terminals[at]);
                terminals[at] = told;
                changed
            }
        }
    }
}

/// What the home shows of `terminal`: what it's called, and its status and why.
fn shown(terminal: &ListedTerminal) -> (&str, Status, &str) {
    let record = &terminal.summary.record;
    (&terminal.title, record.status, &record.status_reason)
}

impl OnHosts {
    /// A list of `host`'s terminals is asked for.
    fn asking(&mut self, host: DeviceId) {
        self.said.entry(host).or_default().since = Some(Vec::new());
    }

    /// The list of `host`'s terminals asked for landed, `listed` when it was answered: what was
    /// heard since it was asked is taken in after it. Whether that changed what's listed.
    fn landed(&mut self, host: DeviceId, listed: Option<Vec<TerminalSummary>>) -> bool {
        let said = self.said.entry(host).or_default();
        let since = said.since.take().unwrap_or_default();
        let Some(listed) = listed else {
            return false;
        };
        let mut terminals = listed.into_iter().map(|summary| said.listed(summary)).collect();
        for event in &since {
            said.took(&mut terminals, event);
        }
        self.listed.set(host, terminals)
    }

    /// Takes in what `host`'s daemon said of a terminal, kept too while a list is under way:
    /// whether that changed what the home shows.
    fn heard(&mut self, host: DeviceId, event: &Event) -> bool {
        let said = self.said.entry(host).or_default();
        if let Some(since) = &mut said.since {
            since.push(event.clone());
        }
        self.listed.change(&host, |terminals| said.took(terminals, event))
    }

    /// Changes what the chats in their provider's own CLI on `host` last said as `change` does:
    /// whether that changed what goes on in a terminal of one.
    fn cli_said(
        &mut self,
        host: DeviceId,
        change: impl FnOnce(&mut HashMap<String, CliChatSummary>),
    ) -> bool {
        let said = self.said.entry(host).or_default();
        change(&mut said.cli);
        self.listed.change(&host, |terminals| {
            let mut changed = false;
            for terminal in terminals {
                let activity = said.activity(&terminal.summary.record);
                if terminal.activity != activity {
                    Arc::make_mut(terminal).activity = activity;
                    changed = true;
                }
            }
            changed
        })
    }
}

impl Terminals {
    /// Forgets `host`'s terminals: it was removed.
    pub fn forget(&self, host: &DeviceId) {
        let mut on_hosts = self.hosts.lock();
        on_hosts.listed.remove(host);
        on_hosts.said.remove(host);
    }
}

/// Changes what's kept of the hosts' terminals as `change` does, which says whether it changed
/// what's listed, and makes the home again when it did.
fn change(shared: &Shared, change: impl FnOnce(&mut OnHosts) -> bool) {
    if change(&mut shared.lists.terminals.hosts.lock()) {
        shared.feed.changed();
    }
}

/// Asks for `host`'s terminals as they are now, and makes the home again.
pub fn list(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    shared.lists.terminals.hosts.lock().asking(host);
    let listed = terminals::list(shared, host);
    let landed = listed.as_ref().ok().cloned();
    change(shared, |on_hosts| on_hosts.landed(host, landed));
    listed.map(drop)
}

/// Takes `host`'s terminals as last told, each with what goes on in it, into `taken`, the home's,
/// where they changed since: whether they did.
pub fn take(
    shared: &Shared,
    host: DeviceId,
    taken: &mut Answered<Vec<Arc<ListedTerminal>>>,
) -> bool {
    taken.take(&shared.lists.terminals.hosts.lock().listed, host)
}

/// Takes in what `host`'s terminal daemon says of a terminal, handed on when it changed what the
/// home shows of them.
pub fn heard(shared: &Shared, host: DeviceId, event: &Event) {
    change(shared, |on_hosts| on_hosts.heard(host, event));
}


/// A chat in its provider's own CLI on `host` says `summary` of itself.
pub fn cli_said(shared: &Shared, host: DeviceId, summary: CliChatSummary) {
    change(shared, |on_hosts| {
        on_hosts.cli_said(host, |cli| drop(cli.insert(summary.chat.0.clone(), summary)))
    });
}

/// `host`'s agent host can't be heard any more: what its CLIs said is forgotten, and told again
/// once its chats are watched again.
pub fn cli_unheard(shared: &Shared, host: DeviceId) {
    change(shared, |on_hosts| on_hosts.cli_said(host, HashMap::clear));
}

#[cfg(test)]
mod tests;
