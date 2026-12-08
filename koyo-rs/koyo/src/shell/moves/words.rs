//! What the window says of a move (`docs/hosts.md` 4.6, 6.1, 6.2): each host by what the person
//! calls it, this Mac as "this Mac", and the sheet's lines, worded from what the host the
//! worktree is on answered (`moves.ask`).

use gpui_kit::App;
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::words::{Named, Naming};
use koyo_workspace_control::{Arriving, Asked, Going, Reason, Terminal};

use crate::hosts::{Host, Hosts};
use crate::model::BranchUnit;
use crate::place::HostId;

/// What the window calls `host` in a move's words: this Mac as "this Mac", a member by its name
/// in the pool, and one the pool no longer lists as another host.
pub(crate) fn named(host: &HostId, cx: &App) -> Named {
    match host {
        HostId::This => Named {
            within: "this Mac".to_owned(),
            starting: "This Mac".to_owned(),
        },
        HostId::Member(_) => {
            let name = Hosts::global(cx).get(host).map(Host::name);
            Named::as_is(name.unwrap_or("another host"))
        }
    }
}

/// How the window names a move of `branch` from `from` to `to`, by its key in the pool when it
/// has one, which tells which of the two a reason names.
pub(crate) fn naming(branch: &str, from: &HostId, to: &HostId, cx: &App) -> Naming {
    Naming {
        branch: branch.to_owned(),
        from: named(from, cx),
        to: named(to, cx),
        to_device: Hosts::global(cx).key_of(to),
    }
}

/// How the window names a move of the worktree `unit` to the host the pool knows by `to`.
pub(crate) fn moved_to(unit: &BranchUnit, to: DeviceId, cx: &App) -> Naming {
    naming(&unit.name(), &unit.host, &Hosts::global(cx).id_of(to), cx)
}

/// What the row of a worktree that couldn't move says under its first line, "Couldn't move to
/// buildbox": why, as 4.6 says it; for a move that failed part way, what git or the host said, as
/// the first line says the rest.
pub(crate) fn why(naming: &Naming, reason: &Reason) -> String {
    match reason {
        Reason::Failed { detail } => detail.clone(),
        reason => reason.sentence(naming),
    }
}

/// What the sheet says of a move named `naming`, as the host the worktree is on answered `asked`:
/// what goes, the chats with it, and that it waits for those at work; the terminals that stop; on
/// a first arrival with files to offer, the line over them. Of a move that can't be made, why.
pub(crate) fn sheet_lines(naming: &Naming, asked: &Asked) -> Vec<String> {
    let (chats, terminals, going) = match asked {
        Asked::Movable {
            chats,
            terminals,
            destinations,
        } => {
            let going = (destinations.iter())
                .find(|destination| Some(destination.host) == naming.to_device)
                .map(|destination| &destination.going);
            (chats, terminals, going)
        }
        Asked::Unmovable { reason } => return vec![reason.sentence(naming)],
    };
    let arrival = match going {
        Some(Going::Arrives { arrival }) => arrival,
        Some(Going::Stopped { reason }) => return vec![reason.sentence(naming)],
        None => return vec![Reason::Offline.sentence(naming)],
    };
    let mut lines = vec![goes(naming, chats.len())];
    if chats.iter().any(|chat| chat.at_work) {
        lines.push(match chats.len() {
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
fn goes(naming: &Naming, chats: usize) -> String {
    let what = match chats {
        0 => "Its commits and its uncommitted changes".to_owned(),
        1 => "Its commits, its uncommitted changes and its chat".to_owned(),
        count => format!("Its commits, its uncommitted changes and its {count} chats"),
    };
    format!(
        "{what} go to {}. {} keeps a copy to come back to.",
        naming.to.within, naming.from.starting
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
