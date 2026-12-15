//! The person's Linux servers, as **Move to**'s Cloud (`docs/cloud.md` 6.4) and New Worktree's
//! **Server** (6.2) list them: each member of the pool whose system says so, online or not, and
//! never a Mac (C2), by name. A server that can't take work from the host the work is on is
//! dimmed with why, as 4.6 of `docs/hosts.md` says it of a host: offline, or without git; then as
//! Cloud there stands, being prepared or not ready. Two builds have no order, so whether one of
//! the two hosts is behind the other is left to the move's own question to the host the work is
//! on (`moves.ask`), which a host lacking a call answers.

use gpui_kit::App;
use koyo_workspace_control::{Reason, new_worktree};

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
        .filter(|host| !host.id().is_this() && host.system().serves())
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
/// none of those reasons names: "Offline".
pub(super) fn why(from: &Host, host: &Host, cx: &App) -> Option<String> {
    let why = why_not(host, cx)?;
    Some(why.sentence(&naming("", &from.id(), &host.id(), cx)))
}

/// Why `host` can't take work now: it's offline, or it has no git, as it said of itself.
fn why_not(host: &Host, cx: &App) -> Option<Reason> {
    if host.link() == Some(Link::Offline) {
        return Some(Reason::Offline);
    }
    let facts = workspace_service::facts(&host.id(), cx)?;
    facts.git.is_none().then_some(Reason::NoGit)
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
    new_worktree::unready(&cloud.readiness)
}
