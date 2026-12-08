//! What the window says of a move (`docs/hosts.md` 4.6, 6.1, 6.2): each host by what the person
//! calls it, this Mac as "this Mac", and the sheet's lines, worded from what the host the
//! worktree is on answered (`moves.ask`).

use gpui_kit::App;
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::words::{Named, Naming};
use koyo_workspace_control::{Asked, Arriving, Reason, Terminal};

use crate::hosts::{Host, Hosts};
use crate::place::HostId;

/// A host as a move's words name it: within a sentence, and at its start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HostName {
    pub within: String,
    pub starting: String,
}

impl HostName {
    /// What the window calls `host`: this Mac as "this Mac", a member by its name in the pool,
    /// and one the pool no longer lists as another host.
    pub(crate) fn of(host: &HostId, cx: &App) -> Self {
        let name = match host {
            HostId::This => {
                return HostName {
                    within: "this Mac".to_owned(),
                    starting: "This Mac".to_owned(),
                };
            }
            HostId::Member(_) => Hosts::global(cx).get(host).map(Host::name),
        };
        let name = name.unwrap_or("another host").to_owned();
        HostName {
            within: name.clone(),
            starting: name,
        }
    }

    fn named(&self) -> Named<'_> {
        Named {
            within: &self.within,
            starting: &self.starting,
        }
    }
}

/// A move as its words name it: the worktree's branch, and the hosts it moves from and to, the
/// latter with its key in the pool, which tells which of the two a reason names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Names {
    pub branch: String,
    pub from: HostName,
    pub to: HostName,
    pub to_key: DeviceId,
}

impl Names {
    /// The sentence 4.6 says of `reason`, with this Mac named as the person calls it.
    pub(crate) fn sentence(&self, reason: &Reason) -> String {
        reason.sentence(Naming {
            branch: &self.branch,
            from: self.from.named(),
            to: self.to.named(),
            to_device: self.to_key,
        })
    }

    /// What the row of a worktree that couldn't move says under its first line, "Couldn't move to
    /// buildbox": why, as 4.6 says it; for a move that failed part way, what git or the host said,
    /// as the first line says the rest.
    pub(crate) fn why(&self, reason: &Reason) -> String {
        match reason {
            Reason::Failed { detail } => detail.clone(),
            reason => self.sentence(reason),
        }
    }
}

/// What the sheet says of a move named `names`, of a worktree with `chats` chats as the window
/// lists them, as the host it's on answered `asked`: what goes, and that it waits for the chats
/// the host said are at work; the terminals that stop; on a first arrival with files to offer,
/// the line over them. Of a move that can't be made, why.
pub(crate) fn sheet_lines(names: &Names, chats: usize, asked: &Asked) -> Vec<String> {
    let (at_work, terminals, arrival) = match asked {
        Asked::Movable {
            chats,
            terminals,
            arrival,
        } => (chats, terminals, arrival),
        Asked::Unmovable(unmovable) => return vec![names.sentence(&unmovable.reason)],
    };
    let chats = chats.max(at_work.len());
    let mut lines = vec![goes(names, chats)];
    if !at_work.is_empty() {
        lines.push(match chats {
            1 => "It moves when its chat finishes.".to_owned(),
            _ => "It moves when its chats finish.".to_owned(),
        });
    }
    if !terminals.is_empty() {
        lines.push(stop(terminals));
    }
    if let Arriving::First { files } = arrival
        && !files.is_empty()
    {
        lines.push("These files git ignores go too:".to_owned());
    }
    lines
}

/// What goes, and what stays: "Its commits, its uncommitted changes and its 2 chats go to
/// buildbox. This Mac keeps a copy to come back to."
fn goes(names: &Names, chats: usize) -> String {
    let what = match chats {
        0 => "Its commits and its uncommitted changes".to_owned(),
        1 => "Its commits, its uncommitted changes and its chat".to_owned(),
        count => format!("Its commits, its uncommitted changes and its {count} chats"),
    };
    format!(
        "{what} go to {}. {} keeps a copy to come back to.",
        names.to.within, names.from.starting
    )
}

/// The terminals that stop, by name: "Its 2 terminals stop: dev, tests."
fn stop(terminals: &[Terminal]) -> String {
    let each: Vec<&str> = terminals.iter().map(name).collect();
    let names = each.join(", ");
    match each.len() {
        1 => format!("Its terminal stops: {names}."),
        count => format!("Its {count} terminals stop: {names}."),
    }
}

/// A terminal as the sheet names it: by its name, or the provider whose CLI it runs as a chat.
fn name(terminal: &Terminal) -> &str {
    match &terminal.chat {
        Some(provider) => crate::providers::display_name(provider),
        None => terminal.name.as_str(),
    }
}
