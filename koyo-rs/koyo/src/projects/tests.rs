//! The window's projects fed from a stand-in of their host's workspace service: listed as it
//! lists them and as it says they change, each one's worktrees followed, added and taken out
//! through it; and a listing it sends again draws nothing. Cloud on a member is followed with
//! them.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{Entity, TestAppContext};
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{Followed, Head, Listing, Readiness, Session, Step, Unready};

use super::read_worktrees;
use crate::hosts::over_pipes;
use crate::budget::{Built, built_after, ratchet};
use crate::hosts::{self, Host, Hosts, Link, Member};
use crate::model::Win;
use crate::place::{HostId, Key, Seat};
use crate::settings;
use crate::shell::{Shared, Shell};
use crate::test_support::{repo, shell_on, shell_with};
use crate::workspace_service::stand_in::{
    Call, StandIn, checkout, cloud, keeping, main_checkout, reach_here, until,
};

/// A stand-in host that keeps a list of projects, as the service does, starting with
/// `projects`: each added by the folder it's given, its only checkout its main one. With a
/// session with it.
fn host_of(projects: &[&Path]) -> (StandIn, Session) {
    StandIn::start(keeping(projects))
}

/// The shell of a window that lists no project yet, this machine's service reached through
/// `session`.
fn shell_over(session: Session, cx: &mut TestAppContext) -> Entity<Shell> {
    let (_, shell) = shell_with(&[], cx);
    cx.update(|cx| reach_here(session, cx));
    shell
}

/// The main checkouts the window lists, each with how many checkouts it shows.
fn listed(shell: &Entity<Shell>, cx: &TestAppContext) -> Vec<(PathBuf, usize)> {
    cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace.projects.iter())
            .map(|project| (project.first_part().seat.path.clone(), project.branches.len()))
            .collect()
    })
}

/// The project the host lists for its folder `root`, by its key.
fn key(root: &Path) -> Key {
    Seat::here(root).stand_in_key()
}

/// The projects of the space shown.
fn in_space(cx: &TestAppContext) -> Vec<Key> {
    cx.read(|cx| {
        (settings::get(cx).shown_space()).map_or_else(Vec::new, |space| space.projects.clone())
    })
}

/// What `task` ends with, run as what it waits on comes from threads of its own.
fn finished<T: 'static>(task: gpui_kit::Task<T>, what: &str, cx: &mut TestAppContext) -> T {
    let done = Rc::new(RefCell::new(None));
    let landing = Rc::clone(&done);
    cx.update(|cx| {
        cx.spawn(async move |_| *landing.borrow_mut() = Some(task.await))
            .detach();
    });
    until(cx, what, |_| done.borrow().is_some());
    done.borrow_mut().take().unwrap()
}

#[gpui_kit::test]
fn the_window_lists_the_hosts_projects_and_follows_each_ones_worktrees(cx: &mut TestAppContext) {
    let app = repo("projects-heard-app", &[("README.md", "hi\n")]);
    let (host, client) = host_of(&[&app]);
    let shell = shell_over(client, cx);
    shell.update(cx, |shell, cx| shell.shared.update(cx, Shared::follow_projects));
    until(cx, "the host's projects listed", |cx| {
        listed(&shell, cx) == [(app.clone(), 1)]
    });
    let asked = host.asked();
    assert_eq!(asked[..2], [Call::FollowProjects, Call::HostFacts]);
    assert!(asked.contains(&Call::FollowWorktrees {
        project: app.clone()
    }));
    assert_eq!(in_space(cx), [key(&app)], "it joined the space shown");
    let selected = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        workspace.project(Win::Main).map(|p| p.key.clone())
    });
    assert_eq!(selected, Some(key(&app)));

    let side = app.with_file_name("projects-heard-side");
    let added = checkout(&side, Head::Branch("side".into()), false);
    host.tell(&Followed {
        project: app.clone(),
        listing: Listing {
            worktrees: vec![main_checkout(&app), added],
            user: Some("me".into()),
        },
    });
    until(cx, "the host's new worktree followed", |cx| {
        listed(&shell, cx) == [(app.clone(), 2)]
    });
    let user = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        (workspace.projects[0].user(&HostId::This)).map(str::to_owned)
    });
    assert_eq!(user.as_deref(), Some("me"));
}

#[gpui_kit::test]
fn a_project_is_added_and_taken_out_through_its_host(cx: &mut TestAppContext) {
    let app = repo("projects-added-app", &[("README.md", "hi\n")]);
    let (host, client) = host_of(&[]);
    let shell = shell_over(client, cx);
    let adding = shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.add_project_at(app.clone(), true, cx))
    });
    let here = key(&app);
    assert_eq!(finished(adding, "the project added", cx), Ok(here.clone()));
    assert_eq!(listed(&shell, cx), [(app.clone(), 1)]);
    assert_eq!(in_space(cx), std::slice::from_ref(&here));
    let selected = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        workspace.project(Win::Main).map(|p| p.key.clone())
    });
    assert_eq!(selected, Some(here.clone()), "selected, as asked");
    let added = Call::AddProject { path: app.clone() };
    assert_eq!(host.asked().first(), Some(&added));

    let removing = shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.remove_project(&here, cx))
    });
    assert_eq!(finished(removing, "the project taken out", cx), Ok(()));
    let removed = Call::RemoveProject {
        project: app.clone(),
    };
    assert!(host.asked().contains(&removed));
    assert!(listed(&shell, cx).is_empty());
    assert!(in_space(cx).is_empty(), "its host lists it no more");
    assert!(app.join("README.md").exists(), "its files stay");
}

#[gpui_kit::test]
fn with_no_service_to_reach_nothing_is_added_or_taken_out(cx: &mut TestAppContext) {
    let app = repo("projects-unreached-app", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&app], cx);
    let adding = shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.add_project_at(app.clone(), true, cx))
    });
    assert!(finished(adding, "refused", cx).is_err());
    let here = key(&app);
    let removing = shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.remove_project(&here, cx))
    });
    assert!(finished(removing, "refused", cx).is_err());
    assert_eq!(listed(&shell, cx), [(app.clone(), 1)], "kept as it was");
    let known = cx.read(crate::workspace_service::known_projects);
    let known: Vec<_> = known.into_iter().map(|(key, _)| key).collect();
    assert_eq!(known, [here], "as the host last listed them");
}

/// The main checkouts the window lists on `host`, each with how many checkouts it shows there.
fn on(shell: &Entity<Shell>, host: HostId, cx: &TestAppContext) -> Vec<(PathBuf, usize)> {
    cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace.projects.iter())
            .filter_map(|project| {
                let part = project.part(&host)?;
                let units = project.branches.iter().filter(|unit| unit.host == host);
                Some((part.seat.path.clone(), units.count()))
            })
            .collect()
    })
}

/// A member's projects follow its service: one another device adds there comes in the window by
/// itself, its worktrees followed, and one removed there goes, with nothing else asked of the
/// member again.
#[gpui_kit::test]
fn a_project_added_or_removed_on_a_member_elsewhere_comes_and_goes_unasked(
    cx: &mut TestAppContext,
) {
    let app = repo("projects-member-app", &[("README.md", "hi\n")]);
    let site = repo("projects-member-site", &[("README.md", "hi\n")]);
    let (host, workspace) = StandIn::serve(keeping(&[&app]));
    let (_, shell) = shell_with(&[], cx);
    let key = DeviceId::from_bytes([9; 32]);
    let member = HostId::Member(key);
    let reached = Member {
        workspace: over_pipes(workspace),
        ..Member::unreachable(key, "Studio")
    };
    cx.update(|cx| hosts::set_members(cx, vec![reached]));
    until(cx, "the member's project listed", |cx| {
        on(&shell, member, cx) == [(app.clone(), 1)]
    });
    let asked = host.asked();
    assert_eq!(asked[..2], [Call::FollowProjects, Call::HostFacts]);

    host.tell_projects(&[&app, &site]);
    until(cx, "the project added elsewhere listed on the member", |cx| {
        on(&shell, member, cx) == [(app.clone(), 1), (site.clone(), 1)]
    });
    host.tell_projects(&[&site]);
    until(cx, "the project removed elsewhere gone", |cx| {
        on(&shell, member, cx) == [(site.clone(), 1)]
    });
    let followed = Call::FollowWorktrees {
        project: site.clone(),
    };
    assert_eq!(host.asked()[asked.len()..], [followed], "nothing asked again");
}

/// How the member stands, as its services' connections went.
fn label(member: HostId, cx: &TestAppContext) -> Option<String> {
    cx.read(|cx| Hosts::global(cx).get(&member).and_then(Host::link).and_then(Link::said))
        .map(|said| said.words)
}

/// A member's link follows its workspace service as it follows its other services: one that
/// can't be reached says Offline, one whose connection ended Reconnecting, and once reached
/// again nothing.
#[gpui_kit::test]
fn a_members_link_follows_its_workspace_service(cx: &mut TestAppContext) {
    let (terminals, _) = koyo_term_session::test_host::Host::new("");
    let (host, connect) = StandIn::serve(keeping(&[]));
    let open = Arc::new(AtomicBool::new(false));
    let opening = Arc::clone(&open);
    let refused = || io::Error::new(io::ErrorKind::ConnectionRefused, "nobody listens");
    let key = DeviceId::from_bytes([8; 32]);
    let member = HostId::Member(key);
    let studio = Member {
        terminals: over_pipes(terminals.connector()),
        workspace: over_pipes(move || {
            if opening.load(Ordering::SeqCst) { connect() } else { Err(refused()) }
        }),
        ..Member::unreachable(key, "Studio")
    };
    let (_, _shell) = shell_with(&[], cx);
    cx.update(|cx| hosts::set_members(cx, vec![studio]));
    until(cx, "an unreached service says so", |cx| label(member, cx).as_deref() == Some("Offline"));

    open.store(true, Ordering::SeqCst);
    until(cx, "a reached service says nothing", |cx| label(member, cx).is_none());

    host.hang_up();
    until(cx, "an ended connection says so", |cx| label(member, cx).as_deref() == Some("Reconnecting"));
    until(cx, "reached again, nothing", |cx| label(member, cx).is_none());
}

/// Cloud on a member is followed as its service says it, and followed again once the
/// connection ended: while it's ended, Cloud there is as it last was and not as it is, and what
/// the service answers once it's reached again is taken, and what it tells after.
#[gpui_kit::test]
fn cloud_on_a_member_is_followed_and_followed_again_once_its_connection_ended(
    cx: &mut TestAppContext,
) {
    let (host, connect) = StandIn::serve(keeping(&[]));
    let open = Arc::new(AtomicBool::new(true));
    let opening = Arc::clone(&open);
    let refused = || io::Error::new(io::ErrorKind::ConnectionRefused, "nobody listens");
    let (_, _shell) = shell_with(&[], cx);
    let key = DeviceId::from_bytes([7; 32]);
    let member = HostId::Member(key);
    let buildbox = Member {
        workspace: over_pipes(move || {
            if opening.load(Ordering::SeqCst) { connect() } else { Err(refused()) }
        }),
        ..Member::unreachable(key, "buildbox")
    };
    cx.update(|cx| hosts::set_members(cx, vec![buildbox]));
    let readiness = |cx: &TestAppContext| {
        cx.read(|cx| {
            let cloud = crate::workspace_service::cloud(&member, cx);
            cloud.map(|cloud| cloud.readiness.clone())
        })
    };
    let no_incus = Some(Readiness::NotReady {
        reason: Unready::NoIncus,
        done: Vec::new(),
        failed: None,
    });
    until(cx, "Cloud as the follow answered", |cx| readiness(cx) == no_incus);

    host.tell_cloud(cloud(Readiness::Ready));
    until(cx, "Cloud as the service told", |cx| readiness(cx) == Some(Readiness::Ready));
    let now = |cx: &TestAppContext| {
        cx.read(|cx| {
            let cloud = crate::workspace_service::cloud_now(&member, cx);
            cloud.map(|cloud| cloud.readiness.clone())
        })
    };
    assert_eq!(now(cx), Some(Readiness::Ready));

    open.store(false, Ordering::SeqCst);
    host.hang_up();
    until(cx, "Cloud no longer as it is", |cx| now(cx).is_none());
    assert_eq!(readiness(cx), Some(Readiness::Ready), "as it last was");
    open.store(true, Ordering::SeqCst);
    until(cx, "Cloud as the follow answered again", |cx| readiness(cx) == no_incus);
    assert_eq!(now(cx), no_incus);
    let follows = (host.asked().iter()).filter(|asked| **asked == Call::FollowCloud).count();
    assert_eq!(follows, 2, "followed again on the new connection");
    let network = Readiness::Preparing {
        done: Vec::new(),
        step: Some(Step::Network),
    };
    host.tell_cloud(cloud(network.clone()));
    until(cx, "Cloud as the service told after", |cx| readiness(cx) == Some(network.clone()));
}

/// A listing the host sends again, the same as the one shown, draws nothing: the shell isn't
/// built again, nor are the chats of its checkouts looked for again.
#[gpui_kit::test]
fn a_listing_the_same_as_the_one_shown_draws_nothing(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("projects-listed-again", cx);
    let built = built_after(window, cx, |cx| {
        shell.update(cx, |shell, cx| {
            (shell.shared).update(cx, |shared, cx| {
                shared.show_worktrees(&root, read_worktrees(&root), cx);
            });
        });
    });
    ratchet(built, Built::default(), "the same listing again");
}
