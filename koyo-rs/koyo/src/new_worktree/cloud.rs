//! New Worktree in Cloud (`docs/cloud.md` 6.2). **On** offers this Mac or Cloud, and under Cloud
//! **Server** names each of the person's Linux servers, a member of the pool whose system says
//! so, online or not, and never a Mac (C2). A server that can't take work is dimmed with why: as
//! **Move to** says it of a host (offline, behind, without git), then as Cloud there stands,
//! being prepared or not ready. With one server ready it's chosen; with no server, Cloud is
//! dimmed with where to add one. A worktree made on a server takes along the files git ignores
//! that its base's host offers, each ticked but those with `prod` in their name (C7). A base with
//! no `.koyo/` environment makes none: an agent sets one up first (C6, 4.1), which **Set Up
//! Environment** offers in **Create**'s place, and **Base on koyo/environment** picks the branch an
//! environment was saved on, when the project has it.

use gpui_kit::{App, Context};
use koyo_gateway_control::System;
use koyo_git::Ref;
use koyo_workspace_control::{ENVIRONMENT_BRANCH, OfferedFile, Readiness};

use super::NewWorktreeDialog;
use crate::hosts::{Hosts, Link};
use crate::modal;
use crate::place::HostId;
use crate::shell::moves;
use crate::workspace_service::{self, on_host};

/// What Cloud says, dimmed, while the person has no Linux server.
const NO_SERVER: &str = "Add a Linux server in Settings → Remote Access.";

/// Where **On** makes the worktree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum On {
    ThisMac,
    /// On one of the person's servers, in a container of its own.
    Cloud,
}

/// A server **Server** offers: what it's called, and why it can't take work now, if it can't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Server {
    pub id: HostId,
    pub name: String,
    pub why: Option<String>,
}

/// What the dialog's main button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Primary {
    Create,
    /// **Set Up Environment**: the base has no `.koyo/` environment for a worktree in Cloud to
    /// be made from, so an agent sets one up first (`set_up_environment`).
    SetUp,
}

/// The files git ignores in the project's main checkout on the base's host, which a worktree
/// made on a server takes along.
pub(crate) enum Files {
    /// Not asked yet: Cloud wasn't chosen, or asking failed, and is asked again as it's chosen.
    Unasked,
    Asking,
    /// Each, ticked or not.
    Offered(Vec<(OfferedFile, bool)>),
}

/// The person's Linux servers, by name, each with why it can't take work now, if it can't.
pub(crate) fn servers(cx: &App) -> Vec<Server> {
    let hosts = Hosts::global(cx);
    (moves::hosts(cx).into_iter())
        .filter_map(|(id, why)| {
            let HostId::Member(_) = id else {
                return None;
            };
            let host = hosts.get(&id).filter(|host| host.system() == Some(System::Linux))?;
            Some(Server {
                id,
                name: host.name().to_owned(),
                why: why.or_else(|| unready(&id, cx)),
            })
        })
        .collect()
}

/// Why Cloud on the server `id` can't take work, as the window last heard it: it's being
/// prepared, or isn't ready, and why: "Not ready for Cloud: its containers get no network." Not
/// heard yet, as the window hasn't reached the server's service, it says so as the server's
/// worktrees' rows do.
fn unready(id: &HostId, cx: &App) -> Option<String> {
    let Some(cloud) = workspace_service::cloud(id, cx) else {
        return Link::Reconnecting.label().map(str::to_owned);
    };
    match &cloud.readiness {
        Readiness::Ready => None,
        Readiness::Preparing { .. } => Some("Preparing for Cloud…".to_owned()),
        Readiness::NotReady { reason } => Some(format!("Not ready for Cloud: {}", reason.why())),
    }
}

/// Whether the offered file at `path` starts ticked: every one but those with `prod` in their
/// name, as `.env.production` (C7).
fn ticked_at_first(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    !name.to_lowercase().contains("prod")
}

impl NewWorktreeDialog {
    /// Why Cloud can't be chosen: the person has no Linux server.
    pub(crate) fn cloud_why(&self, cx: &App) -> Option<&'static str> {
        servers(cx).is_empty().then_some(NO_SERVER)
    }

    /// Makes the worktree `on` this Mac or in Cloud, as **On**'s pills do: Cloud only while the
    /// person has a Linux server, the files the base's host offers asked as it's chosen.
    pub(crate) fn choose(&mut self, on: On, cx: &mut Context<Self>) {
        if on == On::Cloud && self.cloud_why(cx).is_some() {
            return;
        }
        self.on = on;
        if on == On::Cloud && matches!(self.files, Files::Unasked) {
            self.offer_files(cx);
        }
        cx.notify();
    }

    /// Makes the worktree on the server `server`, as its pill under **Server** does.
    pub(crate) fn pick_server(&mut self, server: HostId, cx: &mut Context<Self>) {
        self.picked_server = Some(server);
        cx.notify();
    }

    /// The server a worktree in Cloud is made on: the one picked while it can take work, else
    /// the only one that can; none with several and none picked.
    pub(crate) fn server(&self, cx: &App) -> Option<HostId> {
        let ready: Vec<HostId> = (servers(cx).into_iter())
            .filter(|server| server.why.is_none())
            .map(|server| server.id)
            .collect();
        match (self.picked_server, ready.as_slice()) {
            (Some(picked), _) if ready.contains(&picked) => Some(picked),
            (_, [only]) => Some(*only),
            _ => None,
        }
    }

    /// The host the worktree is made on, once there's one: this Mac, or the server chosen.
    pub(super) fn host_on(&self, cx: &App) -> Option<HostId> {
        match self.on {
            On::ThisMac => Some(HostId::This),
            On::Cloud => self.server(cx),
        }
    }

    /// Whether the worktree takes the files ticked along: in Cloud, made on a server other than
    /// the base's host, which sends it the base.
    pub(super) fn carries_files(&self, cx: &App) -> bool {
        self.on == On::Cloud && self.server(cx) != Some(self.main.host)
    }

    /// What **Create**'s place holds: **Set Up Environment** in Cloud while the base picked has
    /// no environment.
    pub(crate) fn primary(&self) -> Primary {
        let environments = self.project.as_ref().map(|project| &project.environments);
        match (self.on, &self.picked, environments) {
            (On::Cloud, Some(base), Some(environments)) if !environments.contains(base) => {
                Primary::SetUp
            }
            _ => Primary::Create,
        }
    }

    /// What the dialog says of a base with no environment, with **Set Up Environment**: "main
    /// has no .koyo/ environment. An agent can set one up."
    pub(crate) fn no_environment(&self) -> Option<String> {
        let base = self.picked.as_ref()?;
        (self.primary() == Primary::SetUp)
            .then(|| format!("{base} has no .koyo/ environment. An agent can set one up."))
    }

    /// The branch `koyo/environment`, while the base picked has no environment and the project
    /// has that branch with one, which **Base on koyo/environment** picks.
    pub(crate) fn environment_branch(&self) -> Option<&Ref> {
        let project = self.project.as_ref().filter(|_| self.primary() == Primary::SetUp)?;
        (project.environments.iter()).find(|branch| branch.to_string() == ENVIRONMENT_BRANCH)
    }

    /// What the dialog says of `koyo/environment` beside **Base on koyo/environment**, while it
    /// offers it: "koyo/environment has one."
    pub(crate) fn environment_offered(&self) -> Option<String> {
        let branch = self.environment_branch()?;
        Some(format!("{branch} has one."))
    }

    /// **Base on koyo/environment**: picks that branch to start from, which has an environment.
    pub(crate) fn base_on_environment(&mut self, cx: &mut Context<Self>) {
        if let Some(branch) = self.environment_branch().cloned() {
            self.picked = Some(branch);
            self.reveal_picked(cx);
            cx.notify();
        }
    }

    /// Asks the base's host for the files git ignores in the project's main checkout there,
    /// each ticked but those with `prod` in their name; the footer says why it couldn't.
    fn offer_files(&mut self, cx: &mut Context<Self>) {
        self.files = Files::Asking;
        let project = self.main.path.clone();
        let offering = on_host(&self.main.host, cx, move |client| client.offered_files(&project));
        cx.spawn(async move |this, cx| {
            let offered = offering.await;
            this.update(cx, |this, cx| {
                match offered {
                    Ok(offered) => {
                        let ticked = |file: OfferedFile| {
                            let on = ticked_at_first(&file.path);
                            (file, on)
                        };
                        this.files = Files::Offered(offered.files.into_iter().map(ticked).collect());
                    }
                    Err(error) => {
                        this.files = Files::Unasked;
                        modal::fail(&mut this.error, "read the files git ignores", error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The files offered, each with its tick: none until the base's host answered.
    pub(super) fn files(&self) -> &[(OfferedFile, bool)] {
        match &self.files {
            Files::Offered(files) => files,
            Files::Unasked | Files::Asking => &[],
        }
    }

    /// Whether the base's host said which files it offers.
    pub(super) fn files_offered(&self) -> bool {
        matches!(self.files, Files::Offered(_))
    }

    /// The paths of the files ticked.
    pub(super) fn ticked(&self) -> Vec<String> {
        (self.files().iter())
            .filter(|(_, on)| *on)
            .map(|(file, _)| file.path.clone())
            .collect()
    }

    /// Ticks the offered file at `at`, or unticks it.
    pub(crate) fn tick(&mut self, at: usize, on: bool) {
        if let Files::Offered(files) = &mut self.files
            && let Some((_, ticked)) = files.get_mut(at)
        {
            *ticked = on;
        }
    }

    /// The files offered, each by its path with its tick.
    #[cfg(test)]
    pub(crate) fn offered(&self) -> Vec<(String, bool)> {
        (self.files().iter())
            .map(|(file, on)| (file.path.clone(), *on))
            .collect()
    }
}
