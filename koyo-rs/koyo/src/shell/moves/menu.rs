//! **Move to** in a worktree's menu (`docs/hosts.md` 6.2): every other host of the pool, "This
//! Mac" first when the work is elsewhere, then the others by name. A host that can't take work is
//! dimmed with why, beside its name, as New Worktree's **Server** dims a server too (4.6):
//! offline, behind or with the work's host behind it, or without git. A main checkout has none.
//!
//! Which of two hosts is behind the other is read off this Mac's devices list, which says of
//! each member whether it's behind this Mac or this Mac behind it, and the release the one behind
//! needs: two members on the same side of this Mac aren't told apart, and are left to the move's
//! own question to the host the work is on (`moves.ask`).

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{App, NoAction};
use koyo_gateway_control::{Behind, Release};
use koyo_workspace_control::Reason;

use super::MoveWorktreeTo;
use super::words::naming;
use crate::hosts::{Host, Hosts, Link};
use crate::model::BranchUnit;
use crate::place::HostId;
use crate::workspace_service;

/// What a menu calls `host`: "This Mac", or a member by its name.
pub(crate) fn label(host: &Host) -> String {
    match host.id() {
        HostId::This => "This Mac".to_owned(),
        HostId::Member(_) => host.name().to_owned(),
    }
}

/// Why `host` can't take work from `from` now: it's offline, one of the two is behind the
/// other, or it has no git, as it said of itself.
fn why_not(from: &Host, host: &Host, cx: &App) -> Option<Reason> {
    if host.link() == Some(Link::Offline) {
        return Some(Reason::Offline);
    }
    if let Some((behind, needs)) = behind(from, host) {
        let host = Hosts::global(cx).key_of(&behind.id())?;
        let needs = needs.to_string();
        return Some(Reason::Behind { host, needs });
    }
    let facts = workspace_service::facts(&host.id(), cx)?;
    facts.git.is_none().then_some(Reason::NoGit)
}

/// How a host's Koyo stands to this Mac's, as the devices list says it.
enum Stands<'a> {
    /// Behind this Mac, needing this release.
    Older(&'a Release),
    Even,
    /// Ahead of this Mac, which needs this release.
    Newer(&'a Release),
}

fn stands(host: &Host) -> Stands<'_> {
    match host.behind() {
        Some(Behind::ThatDevice { needs }) => Stands::Older(needs),
        Some(Behind::ThisDevice { needs }) => Stands::Newer(needs),
        None => Stands::Even,
    }
}

/// Which of `to` and `from`, where the work is, is behind the other, and the release it needs.
/// None when neither is, or the devices list doesn't tell them apart.
fn behind<'a>(from: &'a Host, to: &'a Host) -> Option<(&'a Host, &'a Release)> {
    match (stands(from), stands(to)) {
        (Stands::Newer(needs), Stands::Even | Stands::Older(_))
        | (Stands::Even, Stands::Older(needs)) => Some((to, needs)),
        (Stands::Even | Stands::Older(_), Stands::Newer(needs))
        | (Stands::Older(needs), Stands::Even) => Some((from, needs)),
        (Stands::Even, Stands::Even)
        | (Stands::Older(_), Stands::Older(_))
        | (Stands::Newer(_), Stands::Newer(_)) => None,
    }
}

/// Every host of the pool, this Mac first, then the others by name, each with why it can't take
/// work from `from` now, if it can't, worded as 4.6 says it, with no branch, which none of those
/// reasons names; none when the pool doesn't list `from`.
fn listed(from: &HostId, cx: &App) -> Vec<(HostId, Option<String>)> {
    let pool = Hosts::global(cx);
    let Some(from) = pool.get(from) else {
        return Vec::new();
    };
    let mut hosts: Vec<&Host> = pool.all().collect();
    hosts.sort_by_key(|host| (!host.id().is_this(), host.name().to_owned()));
    let said = |host: &Host, why: Reason| why.sentence(&naming("", &from.id(), &host.id(), cx));
    (hosts.into_iter())
        .map(|host| (host.id(), why_not(from, host, cx).map(|why| said(host, why))))
        .collect()
}

/// Every host of the pool, this Mac first, then the others by name, each with why it can't take
/// work from this Mac now, if it can't: as New Worktree's **Server** dims the Linux servers
/// among them (`docs/cloud.md` 6.2).
pub(crate) fn hosts(cx: &App) -> Vec<(HostId, Option<String>)> {
    listed(&HostId::This, cx)
}

/// The hosts a worktree on `from` can move to, each with why it can't take it, if it can't:
/// this Mac first when the work is elsewhere, then the others by name. None when the pool
/// doesn't list `from`, which no move then starts from.
pub(crate) fn destinations(from: &HostId, cx: &App) -> Vec<(HostId, Option<String>)> {
    let mut hosts = listed(from, cx);
    hosts.retain(|(host, _)| host != from);
    hosts
}

/// **Move to**, for the worktree `unit`, with the hosts it can go to: none for a main checkout,
/// or with no other host in the pool.
pub(crate) fn move_to(unit: &BranchUnit, cx: &App) -> Option<NativeMenu> {
    if unit.is_main() {
        return None;
    }
    let hosts = Hosts::global(cx);
    let destinations = destinations(&unit.host, cx);
    if destinations.is_empty() {
        return None;
    }
    let menu = (destinations.into_iter()).fold(NativeMenu::new(), |menu, (to, why)| {
        let name = hosts.get(&to).map(label).unwrap_or_default();
        match why {
            Some(why) => {
                menu.menu_with_disabled(format!("{name} · {why}"), true, Box::new(NoAction))
            }
            None => menu.menu(name, Box::new(MoveWorktreeTo(unit.id.clone(), to))),
        }
    });
    Some(menu)
}

#[cfg(test)]
mod tests;
