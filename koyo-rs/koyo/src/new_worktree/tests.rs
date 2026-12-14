//! New Worktree in Cloud (`docs/cloud.md` 6.2): **On** offers this Mac or Cloud, and **Server**
//! each Linux server of the pool, dimmed with why it can't take work, never a Mac; Cloud dimmed
//! with where to add a server while there's none; the files git ignores that go too, each
//! ticked but those with `prod` in their name; **Set Up Environment** in **Create**'s place for a
//! base without an environment, and **Base on koyo/environment** when the project has that
//! branch with one; and a worktree made on a server, its chat opened once its container runs.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use koyo_gateway_control::{Behind, DeviceId, System};
use koyo_workspace_control::{
    Bases, Check, ContainerState, ContainerStep, CreatedIn, Followed, Head, Listing, Offered,
    OfferedFile, Readiness, Ref, Start, Step, Unready, Worktree,
};
use serde_json::Value;

use super::NewWorktreeDialog;
use super::cloud::{On, Primary};
use crate::hosts::{self, Member, Pool};
use crate::modal;
use crate::model::{BranchUnit, PaneKind};
use crate::place::{HostId, Seat};
use crate::shell::Shell;
use crate::shell::moves::{Server, servers};
use crate::test_support::{shell_on, under_way};
use crate::workspace_service::stand_in::{
    Answers, Call, StandIn, checkout, cloud, keeping, listed_by_service, main_checkout, reach_here,
    until,
};

pub(super) const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
pub(super) const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);
const MINI: DeviceId = DeviceId::from_bytes([3; 32]);

/// `value` as JSON, as a stand-in agent host answers it.
pub(super) fn json(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

/// The local branch `branch`, as the host lists it.
fn local(branch: &str) -> Ref {
    Ref::Local {
        branch: branch.into(),
    }
}

pub(super) fn main_branch() -> Ref {
    local("main")
}

/// The project's host, this Mac, which lists `root`'s branches, `main` with a `.koyo/`
/// environment when `environment`, and offers the files git ignores there.
pub(super) fn this_mac(root: &Path, environment: bool, cx: &mut TestAppContext) -> StandIn {
    let environments = if environment { vec![main_branch()] } else { Vec::new() };
    listing(root, (vec![main_branch()], environments), cx)
}

/// The project's host, this Mac, which lists `branches` of `root`, `main` its default, those of
/// `environments` with a `.koyo/` environment, and offers the files git ignores there.
fn listing(
    root: &Path,
    (branches, environments): (Vec<Ref>, Vec<Ref>),
    cx: &mut TestAppContext,
) -> StandIn {
    let offered = [".env", ".env.production", "api/.env.prod.local", "prod/.env", ".envrc"];
    let folder = Path::new("/work").join(root.file_name().unwrap_or_default());
    let (stand_in, client) = StandIn::start(Answers {
        branches: Some(Box::new(move |_, _| {
            Ok(Bases {
                branches: branches.clone(),
                default: Some(main_branch()),
                prefix: None,
                environments: environments.clone(),
                folder: folder.clone(),
            })
        })),
        offered_files: Some(Box::new(move |_| {
            Ok(Offered {
                files: (offered.iter())
                    .map(|path| OfferedFile {
                        path: (*path).to_owned(),
                        size: 12,
                    })
                    .collect(),
            })
        })),
        ..keeping(&[root])
    });
    cx.update(|cx| reach_here(client, cx));
    stand_in
}

/// The member `key` called `name`, a Linux server whose Cloud is `readiness`, its terminal
/// daemon reached, answering as `answer` has it answer over that, as a server that holds no
/// project otherwise.
pub(super) fn server(
    (key, name): (DeviceId, &str),
    readiness: Readiness,
    answer: impl FnOnce(Answers) -> Answers,
) -> (StandIn, Member) {
    let (stand_in, connect) = StandIn::serve(answer(Answers {
        cloud: Some(Box::new(move || Ok(cloud(readiness.clone())))),
        ..keeping(&[])
    }));
    let (terminals, _) = koyo_term_session::test_host::Host::new("");
    let member = Member {
        system: Some(System::Linux),
        terminals: Box::new(terminals.connector()),
        workspace: Box::new(connect),
        ..Member::unreachable(key, name)
    };
    (stand_in, member)
}

/// A Linux server whose Cloud is `readiness`, which is asked nothing else.
fn idle(key: (DeviceId, &str), readiness: Readiness) -> Member {
    server(key, readiness, |answers| answers).1
}

pub(super) fn pool(members: Vec<Member>, cx: &mut TestAppContext) {
    cx.update(|cx| hosts::follow_pool(cx, Some(Pool::On { this: (THIS, "Mac".to_owned()), members })));
}

/// Opens New Worktree over `window` for the project whose main checkout on this Mac is `root`,
/// once it read the branches there.
pub(super) fn open(
    (window, shell): (AnyWindowHandle, &Entity<Shell>),
    root: &Path,
    cx: &mut TestAppContext,
) -> Entity<NewWorktreeDialog> {
    let key = shell.read_with(cx, |shell, _| shell.workspace.projects[0].key.clone());
    let opened = shell.downgrade();
    cx.update_window(window, |_, window, cx| {
        super::open(opened, (key, Seat::here(root)), window, cx);
    })
    .unwrap();
    until(cx, "the dialog", |cx| cx.read(modal::current::<NewWorktreeDialog>).is_some());
    let dialog = cx.read(modal::current::<NewWorktreeDialog>).unwrap();
    let read = |cx: &mut TestAppContext| dialog.read_with(cx, |dialog, _| dialog.project.is_some());
    until(cx, "the branches read", read);
    dialog
}

/// Names the worktree in `dialog` "fix login".
pub(super) fn name_it(dialog: &Entity<NewWorktreeDialog>, cx: &mut TestAppContext) {
    let over = cx.read(modal::window).unwrap();
    cx.update_window(over, |_, window, cx| {
        dialog.update(cx, |dialog, cx| {
            (dialog.name).update(cx, |input, cx| input.set_value("fix login", window, cx));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn server_lists_each_linux_server_by_name_dimmed_with_why_and_never_a_mac(
    cx: &mut TestAppContext,
) {
    let (window, shell, root) = shell_on("new-worktree-servers", cx);
    this_mac(&root, true, cx);
    listed_by_service(&shell, cx);
    let key = |byte| DeviceId::from_bytes([byte; 32]);
    let (attic, forge, studio, vault) = (key(4), key(5), key(6), key(7));
    let behind = Member {
        behind: Some(Behind::ThatDevice {
            needs: "1.9".parse().unwrap(),
        }),
        ..idle((studio, "studio"), Readiness::Ready)
    };
    let offline = Member {
        system: Some(System::Linux),
        ..Member::unreachable(attic, "attic")
    };
    let cut_off = Unready::NoNetwork {
        bridge: "koyobr0".into(),
        failed: Check::Name,
    };
    let preparing = Readiness::Preparing {
        done: Vec::new(),
        step: None,
    };
    let cut_off = Readiness::NotReady {
        reason: cut_off,
        done: Vec::new(),
        failed: Some(Step::Network),
    };
    let mac = Member {
        system: Some(System::MacOs),
        ..idle((MINI, "mini"), Readiness::Ready)
    };
    pool(
        vec![
            idle((BUILDBOX, "buildbox"), Readiness::Ready),
            offline,
            idle((forge, "forge"), preparing),
            behind,
            idle((vault, "vault"), cut_off),
            mac,
        ],
        cx,
    );
    let named = |id, name: &str, why: Option<&str>| Server {
        id: HostId::Member(id),
        name: name.to_owned(),
        why: why.map(str::to_owned),
    };
    let listed = [
        named(attic, "attic", Some("Offline")),
        named(BUILDBOX, "buildbox", None),
        named(forge, "forge", Some("Preparing for Cloud")),
        named(studio, "studio", Some("Needs Koyo 1.9 or later")),
        named(vault, "vault", Some("Not ready for Cloud: its containers get no network.")),
    ];
    until(cx, "each server heard", |cx| cx.read(|cx| servers(&HostId::This, cx)) == listed);

    let dialog = open((window, &shell), &root, cx);
    let (on, chosen) = dialog.read_with(cx, |dialog, cx| (dialog.on, dialog.server(cx)));
    assert_eq!(on, On::ThisMac, "this Mac chosen");
    assert_eq!(chosen, Some(HostId::Member(BUILDBOX)), "the one server ready chosen");
    dialog.update(cx, |dialog, cx| {
        dialog.choose(On::Cloud, cx);
        dialog.pick_server(HostId::Member(forge), cx);
    });
    let (on, chosen) = dialog.read_with(cx, |dialog, cx| (dialog.on, dialog.server(cx)));
    assert_eq!(on, On::Cloud);
    assert_eq!(chosen, Some(HostId::Member(BUILDBOX)), "one that can't take work isn't chosen");
}

#[gpui_kit::test]
fn with_no_linux_server_cloud_is_dimmed_with_where_to_add_one(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("new-worktree-no-server", cx);
    this_mac(&root, true, cx);
    listed_by_service(&shell, cx);
    let mac = Member {
        system: Some(System::MacOs),
        ..idle((MINI, "mini"), Readiness::Ready)
    };
    pool(vec![mac], cx);
    let dialog = open((window, &shell), &root, cx);
    let cloud = dialog.read_with(cx, NewWorktreeDialog::cloud_why);
    assert_eq!(cloud, Some("Add a Linux server in Settings → Remote Access."));
    dialog.update(cx, |dialog, cx| dialog.choose(On::Cloud, cx));
    assert_eq!(dialog.read_with(cx, |dialog, _| dialog.on), On::ThisMac, "Cloud can't be chosen");
}

/// Has the pool's one server be buildbox, ready for Cloud, once the window heard so.
pub(super) fn buildbox_ready(cx: &mut TestAppContext) {
    pool(vec![idle((BUILDBOX, "buildbox"), Readiness::Ready)], cx);
    let ready = |cx: &mut TestAppContext| {
        cx.read(|cx| servers(&HostId::This, cx)).first().is_some_and(|server| server.why.is_none())
    };
    until(cx, "buildbox ready", ready);
}

/// What `dialog` offers in **Create**'s place, what it says of a base with no environment and
/// of `koyo/environment`, and whether **Create** makes a worktree.
fn offers(
    dialog: &Entity<NewWorktreeDialog>,
    cx: &mut TestAppContext,
) -> (Primary, Option<String>, Option<String>, bool) {
    dialog.read_with(cx, |dialog, cx| {
        let (no_environment, offered) = (dialog.no_environment(), dialog.environment_offered());
        (dialog.primary(), no_environment, offered, dialog.ready(cx).is_some())
    })
}

#[gpui_kit::test]
fn a_base_without_an_environment_offers_set_up_environment_in_cloud(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("new-worktree-no-environment", cx);
    this_mac(&root, false, cx);
    listed_by_service(&shell, cx);
    buildbox_ready(cx);
    let dialog = open((window, &shell), &root, cx);
    name_it(&dialog, cx);
    let on_this_mac = (Primary::Create, None, None, true);
    assert_eq!(offers(&dialog, cx), on_this_mac, "on this Mac, no environment's needed");
    dialog.update(cx, |dialog, cx| dialog.choose(On::Cloud, cx));
    let said = "main has no .koyo/ environment. An agent can set one up.";
    assert_eq!(offers(&dialog, cx), (Primary::SetUp, Some(said.to_owned()), None, false));
    let set_up = |cx: &mut TestAppContext| dialog.read_with(cx, NewWorktreeDialog::setting_up);
    until(cx, "Set Up Environment, once the files are offered", |cx| set_up(cx).is_some());
    let setting_up = set_up(cx).unwrap();
    assert_eq!(setting_up.base, koyo_git::Ref::Local("main".into()));
    assert_eq!(setting_up.server, (HostId::Member(BUILDBOX), "buildbox".to_owned()));
}

#[gpui_kit::test]
fn with_koyo_environment_it_offers_to_base_on_it(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("new-worktree-base-on-environment", cx);
    let environment = local("koyo/environment");
    listing(&root, (vec![main_branch(), environment.clone()], vec![environment]), cx);
    listed_by_service(&shell, cx);
    buildbox_ready(cx);
    let dialog = open((window, &shell), &root, cx);
    name_it(&dialog, cx);
    dialog.update(cx, |dialog, cx| dialog.choose(On::Cloud, cx));
    let said = "main has no .koyo/ environment. An agent can set one up.".to_owned();
    let has_one = "koyo/environment has one.".to_owned();
    assert_eq!(offers(&dialog, cx), (Primary::SetUp, Some(said), Some(has_one), false));

    dialog.update(cx, NewWorktreeDialog::base_on_environment);
    let picked = dialog.read_with(cx, |dialog, _| dialog.picked.clone());
    assert_eq!(picked, Some(koyo_git::Ref::Local("koyo/environment".into())));
    let offered = |cx: &mut TestAppContext| offers(&dialog, cx);
    until(cx, "Create, once the files are offered", |cx| offered(cx).3);
    assert_eq!(offered(cx), (Primary::Create, None, None, true), "it has an environment");
}

/// fix-login as buildbox lists it at `made`, its container as `container` says.
fn fix_login(made: &Path, container: ContainerState) -> Worktree {
    Worktree {
        container: Some(container),
        ..checkout(made, Head::Branch("fix-login".into()), false)
    }
}

#[gpui_kit::test]
fn a_worktree_in_cloud_takes_the_files_ticked_and_its_chat_opens_once_its_container_runs(
    cx: &mut TestAppContext,
) {
    let (window, shell, root) = shell_on("new-worktree-cloud", cx);
    let here = this_mac(&root, true, cx);
    listed_by_service(&shell, cx);
    let key = shell.read_with(cx, |shell, _| shell.workspace.projects[0].key.clone());
    let project = PathBuf::from("/var/lib/koyo/projects/project");
    let made = PathBuf::from("/var/lib/koyo/work/project-fix-login");
    let making = ContainerState::Working {
        step: ContainerStep::Container,
        pace: under_way(1_781_000_000),
    };
    let listed = vec![main_checkout(&project), fix_login(&made, making)];
    let (in_project, answer_key) = (project.clone(), key.clone());
    let made_in = listed[1].clone();
    let (there, member) = server((BUILDBOX, "buildbox"), Readiness::Ready, move |answers| Answers {
        create_worktree_from: Some(Box::new(move |_, _, _, _| {
            Ok(CreatedIn {
                project: koyo_workspace_control::Project {
                    path: in_project.clone(),
                    key: answer_key.clone(),
                    name: "project".into(),
                },
                worktree: made_in.clone(),
            })
        })),
        worktrees: Some(Box::new(move |_| {
            Ok(Listing {
                worktrees: listed.clone(),
                user: None,
            })
        })),
        ..answers
    });
    pool(vec![member], cx);
    let dialog = open((window, &shell), &root, cx);
    dialog.update(cx, |dialog, cx| dialog.choose(On::Cloud, cx));
    let offered = |cx: &mut TestAppContext| dialog.read_with(cx, |dialog, _| dialog.offered());
    until(cx, "the files offered", |cx| !offered(cx).is_empty());
    let ticks = [
        (".env", true),
        (".env.production", false),
        ("api/.env.prod.local", false),
        ("prod/.env", true),
        (".envrc", true),
    ];
    let ticks = ticks.map(|(path, on)| (path.to_owned(), on));
    assert_eq!(offered(cx), ticks, "each ticked but those with prod in their name");
    let asked_here = Call::OfferedFiles {
        project: root.clone(),
    };
    assert!(here.asked().contains(&asked_here), "offered by the base's host");

    name_it(&dialog, cx);
    let over = cx.read(modal::window).unwrap();
    cx.update_window(over, |_, window, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.tick(4, false);
            dialog.create(window, cx);
        });
    })
    .unwrap();
    let asked = Call::CreateWorktreeFrom {
        key,
        name: "fix login".into(),
        start: Start::NewBranch {
            base: main_branch(),
            prefix: None,
        },
        from: THIS,
        files: vec![".env".into(), "prod/.env".into()],
    };
    until(cx, "made on buildbox", |_| there.asked().contains(&asked));
    let shown = Seat {
        host: HostId::Member(BUILDBOX),
        path: made.clone(),
    };
    let selected = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| shell.workspace.branch().map(BranchUnit::seat))
    };
    until(cx, "selected where it was made", |cx| selected(cx) == Some(shown.clone()));
    let chats = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| {
            let unit = shell.workspace.branch();
            let panes = unit.into_iter().flat_map(|unit| unit.tabs().iter().flat_map(|tab| tab.panes()));
            panes.filter(|pane| pane.kind() == PaneKind::Chat).count()
        })
    };
    assert_eq!(chats(cx), 0, "no chat while its container is made");

    there.tell(&Followed {
        project: project.clone(),
        listing: Listing {
            worktrees: vec![main_checkout(&project), fix_login(&made, ContainerState::Running)],
            user: None,
        },
    });
    until(cx, "its chat, once its container runs", |cx| chats(cx) == 1);
}
