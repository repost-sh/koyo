//! The person's Linux servers, as **Move to**'s Cloud (`docs/cloud.md` 6.4) and New Worktree's
//! **Server** (6.2) list them: each member of the pool whose system says so, online or not, and
//! never a Mac (C2), by name. A server that can't take work from the host the work is on is
//! dimmed with why, as 4.6 of `docs/hosts.md` says it of a host: offline, behind or with the
//! work's host behind it, or without git; then as Cloud there stands, being prepared or not
//! ready.
//!
//! Which of two hosts is behind the other is read off this Mac's devices list, which says of
//! each member whether it's behind this Mac or this Mac behind it, and the release the one behind
//! needs: two members on the same side of this Mac aren't told apart, and are left to the move's
//! own question to the host the work is on (`moves.ask`).

use gpui_kit::App;
use koyo_gateway_control::{Behind, Release, System};
use koyo_workspace_control::{Readiness, Reason};

use super::words::naming;
use crate::hosts::{Host, Hosts, Link};
use crate::place::HostId;
use crate::workspace_service;

/// What Cloud says, dimmed, while the person has no Linux server.
pub(crate) const NO_SERVER: &str = "Add a Linux server in Settings → Remote Access.";

/// A server Cloud offers: what it's called, and why it can't take work now, if it can't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Server {
    pub id: HostId,
    pub name: String,
    pub why: Option<String>,
}

/// The person's Linux servers, by name, each with why it can't take work from `from` now, if
/// it can't; `from` among them when it's one. None when the pool doesn't list `from`.
pub(crate) fn servers(from: &HostId, cx: &App) -> Vec<Server> {
    let pool = Hosts::global(cx);
    let Some(from) = pool.get(from) else {
        return Vec::new();
    };
    let mut listed: Vec<&Host> = (pool.all())
        .filter(|host| !host.id().is_this() && host.system().is_some_and(System::serves))
        .collect();
    listed.sort_by_key(|host| host.name().to_owned());
    (listed.into_iter())
        .map(|host| Server {
            id: host.id(),
            name: host.name().to_owned(),
            why: why(from, host, cx).or_else(|| unready(&host.id(), cx)),
        })
        .collect()
}

/// Why `host` can't take work from `from` now, worded as 4.6 says it, with no branch, which
/// none of those reasons names: "Offline", "Needs Koyo 1.9 or later".
pub(super) fn why(from: &Host, host: &Host, cx: &App) -> Option<String> {
    let why = why_not(from, host, cx)?;
    Some(why.sentence(&naming("", &from.id(), &host.id(), cx)))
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

/// Why Cloud on the server `id` can't take work, as the window last heard it: it's being
/// prepared, a status, as a menu's dimmed item says one, with no "…", which in a menu reads as an
/// item that opens a sheet; or it isn't ready, and why: "Not ready for Cloud: its containers get
/// no network." Not heard yet, as the window hasn't reached the server's service, it's
/// "Reconnecting", the status the server's worktrees' rows say, with no "…" either.
fn unready(id: &HostId, cx: &App) -> Option<String> {
    let Some(cloud) = workspace_service::cloud(id, cx) else {
        return Link::Reconnecting.said().map(|said| said.words);
    };
    match &cloud.readiness {
        Readiness::Ready => None,
        Readiness::Preparing { .. } => Some("Preparing for Cloud".to_owned()),
        Readiness::NotReady { reason, .. } => {
            Some(format!("Not ready for Cloud: {}", reason.why()))
        }
    }
}
