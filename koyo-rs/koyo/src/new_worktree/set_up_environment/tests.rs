//! Set Up Environment (`docs/cloud.md` 4.2, 6.3), as the window does it against a server's and an
//! agent host's stand-ins: the sheet's words; **Start** making the worktree on
//! `koyo/environment` with the files ticked; the chat made at once on Claude with full access and
//! the setup brief, told what to set up only once the container runs; and the Environment panel
//! beside it, following the environment, saving it to this Mac, and sending a failed save to the
//! agent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui_kit::{AppContext as _, Entity, TestAppContext};
use koyo_agent::protocol::ids::{ThreadId, Time};
use koyo_agent::protocol::methods::{Catalog, CreateParams, Model, TabParams};
use koyo_agent::protocol::model::{Effort, Mode, Status, Thread, ThreadSummary, TitleSource};
use koyo_workspace_control::{
    ContainerState, ContainerStep, CreatedIn, Environment, Followed, FollowedEnvironment, Head,
    KoyoYml, Listing, Nix, Package, Part, Readiness, Request, Save, SaveStep, Worktree,
    WorktreeId, Written,
};
use serde_json::{Value, json};

use super::super::NewWorktreeDialog;
use super::super::cloud::On;
use super::super::tests::{BUILDBOX, THIS, json, main_branch, open, pool, server, this_mac};
use super::render::{body, title};
use super::{SetUp, SetUpSheet, first_message};
use crate::chat::tests::stand_in::{Reply, StandIn as AgentHost, told};
use crate::chat::tests::summary;
use crate::checklist::{Line, Mark};
use crate::hosts::Member;
use crate::model::{BranchUnit, PaneKind};
use crate::modal;
use crate::place::{HostId, Seat};
use crate::right_panel::View;
use crate::right_panel::environment::{EnvironmentPanel, Offer, to_agent};
use crate::shell::Shell;
use crate::test_support::shell_on;
use crate::workspace_service::stand_in::{
    StandIn, checkout, listed_by_service, main_checkout, until,
};

mod again;
mod catalog;

/// The id the agent host's stand-in gives the chat it makes.
const MADE: &str = "0193a2f0-6c1e-7b3a-9f21-00000000e001";
/// What the person tells the agent in the sheet.
const WORDS: &str = "Postgres runs in Docker on this team's Macs.";

/// What Claude lists on the server.
fn catalog() -> Catalog {
    Catalog {
        models: vec![Model {
            id: "opus".into(),
            name: "Opus 5.5".into(),
            label: "Opus 5.5".into(),
            runs: Some("claude-opus-5-5".into()),
            efforts: vec![Effort::Medium, Effort::High],
            fast: false,
            auto: true,
        }],
        commands: Vec::new(),
        default_mode: Some(Mode::Auto),
        default_model: Some("opus".into()),
    }
}

/// The chat the stand-in makes for `params`.
fn thread_of(params: CreateParams) -> Thread {
    let at = Time("2026-12-09T10:00:00.000Z".into());
    Thread {
        id: ThreadId(MADE.into()),
        cwd: params.cwd,
        title: "A new chat".into(),
        title_source: TitleSource::Seed,
        provider: params.provider.unwrap_or_else(|| "claude".into()),
        model: params.model,
        effort: params.effort,
        fast: params.fast,
        permission: params.permission,
        plan: params.plan,
        session_id: None,
        resume_at: None,
        files_settled_at: None,
        queue_held: false,
        tab_open: false,
        parent: None,
        progress: None,
        created_at: at.clone(),
        updated_at: at,
        read_at: None,
        seq: 1,
        folders: Vec::new(),
        arrival: None,
        brief: params.brief,
    }
}

/// What the host lists of `thread`, with what it was made for, its agent at work when `works`.
fn listed(thread: &Thread, works: bool) -> ThreadSummary {
    ThreadSummary {
        brief: thread.brief,
        status: if works { Status::Working } else { Status::Idle },
        ..summary(&thread.id.0, Path::new(&thread.cwd), &thread.title, thread.tab_open)
    }
}

/// The server's agent host, which keeps `kept`, a chat made before, if there's one; makes the
/// chat it's asked for and tells of it, as the host does; and tells, as it takes a message, that
/// its agent is at work when `works`, and done otherwise.
fn agent_host(name: &str, works: bool, kept: Option<Thread>) -> AgentHost {
    let made = Arc::new(Mutex::new(kept));
    AgentHost::start(name, move |request| {
        let params = request["params"].clone();
        let mut made = made.lock().unwrap();
        let telling: Vec<ThreadSummary> = made.iter().map(|thread| listed(thread, works)).collect();
        match request["method"].as_str().unwrap_or_default() {
            "threads.watch" => Reply::of(json(telling)),
            "catalog" => Reply::of(json(catalog())),
            "threads.create" => {
                let thread = thread_of(serde_json::from_value(params).unwrap());
                *made = Some(thread.clone());
                Reply {
                    events: vec![told(&listed(&thread, false))],
                    ..Reply::of(json(thread))
                }
            }
            "threads.tab" => {
                let tab: TabParams = serde_json::from_value(params).unwrap();
                if let Some(thread) = made.as_mut().filter(|thread| thread.id == tab.thread_id) {
                    thread.tab_open = tab.open;
                }
                Reply::of(json!({}))
            }
            "threads.open" => {
                Reply::of(json!({ "thread": *made, "runs": [], "items": [], "requests": [] }))
            }
            "turns.send" => Reply {
                events: telling.iter().map(told).collect(),
                ..Reply::of(json!({ "runId": "run-1", "delivered": "started" }))
            },
            _ => Reply::of(json!({})),
        }
    })
}

/// The worktree an agent sets the project's environment up in, as buildbox lists it at `made`,
/// its container as `container` says.
fn environment(made: &Path, container: ContainerState) -> Worktree {
    Worktree {
        container: Some(container),
        ..checkout(made, Head::Branch("koyo/environment".into()), false)
    }
}

/// A set-up under way: the window's shell, buildbox's and its agent host's stand-ins, the
/// project's and the worktree's folders on buildbox, the worktree's id, and the project's name.
struct Rig {
    shell: Entity<Shell>,
    there: StandIn,
    agent: AgentHost,
    project: PathBuf,
    made: PathBuf,
    id: WorktreeId,
    name: String,
}

impl Rig {
    /// Where the worktree is: on buildbox, in its folder there.
    fn seat(&self) -> Seat {
        Seat {
            host: HostId::Member(BUILDBOX),
            path: self.made.clone(),
        }
    }

    /// The worktree's Environment panel, once it's made.
    fn panel(&self, cx: &TestAppContext) -> Option<Entity<EnvironmentPanel>> {
        let seat = self.seat();
        self.shell.read_with(cx, |shell, _| shell.right_panel.environment_at(&seat).cloned())
    }

    /// What the panel says now: the setup under way, its sentence, a save's checklist, the
    /// output and what it offers.
    fn said(&self, cx: &TestAppContext) -> Option<Said> {
        let panel = self.panel(cx)?;
        panel.read_with(cx, |panel, _| {
            let said = panel.said()?;
            let output = said.output.map(str::to_owned);
            Some((said.working, said.sentence, said.checklist, output, said.offer))
        })
    }

    /// Has buildbox tell the window the environment is `environment` now.
    fn tell(&self, environment: Environment) {
        self.there.tell_environment(FollowedEnvironment {
            project: self.project.clone(),
            worktree: self.id.clone(),
            environment,
        });
    }

    /// Has buildbox tell the window the worktree's container is `container` now.
    fn container(&self, container: ContainerState) {
        self.there.tell(Followed {
            project: self.project.clone(),
            worktrees: vec![main_checkout(&self.project), environment(&self.made, container)],
            user: None,
        });
    }
}

type Said = (Option<String>, Option<String>, Vec<Line>, Option<String>, Option<Offer>);

/// What's written once the agent wrote `.koyo/`.
fn written() -> Written {
    Written {
        tree: Some("4b825dc6".into()),
        nix: Nix {
            nixpkgs: Part::Read("nixos-26.11".into()),
            packages: Part::Read(vec![Package {
                name: "nodejs".into(),
                version: Some("22.11.0".into()),
            }]),
        },
        dependencies: Part::Read(Vec::new()),
        services: Part::Read(Vec::new()),
        yml: Part::Read(KoyoYml {
            install: Some("pnpm install --frozen-lockfile".into()),
            start: Some("pnpm db:up".into()),
            processes: BTreeMap::new(),
        }),
    }
}

/// What the server tells of the environment while the worktree's container is made: nothing
/// written yet.
fn nothing_yet() -> Environment {
    Environment {
        written: Written::default(),
        save: Save::Unsaved,
    }
}

/// What the panel says while the worktree's container, of the project called `name`, is made.
fn making(name: &str) -> Said {
    (Some(format!("Making {name}'s container")), None, Vec::new(), None, None)
}

/// What the panel says while the agent sets the environment of the project called `name` up.
fn setting_up(name: &str) -> Said {
    (Some(format!("Setting up {name}'s environment")), None, Vec::new(), None, None)
}

/// Opens New Worktree in Cloud over a project of this Mac's whose `main` has no environment, and
/// has **Set Up Environment** open the sheet, `.envrc` unticked, the person's words typed in it,
/// then **Start**: the sheet as it opened, and what it's setting up then. The server's agent
/// host tells that its agent is at work once it takes a message when `works`.
fn started(name: &str, works: bool, cx: &mut TestAppContext) -> Rig {
    let (window, shell, root) = shell_on(name, cx);
    this_mac(&root, false, cx);
    listed_by_service(&shell, cx);
    let key = shell.read_with(cx, |shell, _| shell.workspace.projects[0].key.clone());
    let named = root.file_name().unwrap().to_string_lossy().into_owned();
    let project = PathBuf::from(format!("/var/lib/koyo/projects/{named}"));
    let made = PathBuf::from(format!("/var/lib/koyo/work/{named}-environment"));
    let making = environment(&made, ContainerState::Working { step: ContainerStep::Container });
    let listed = vec![main_checkout(&project), making.clone()];
    let (in_project, answer_key, answer_name) = (project.clone(), key.clone(), named.clone());
    let (there, member) = server((BUILDBOX, "buildbox"), Readiness::Ready, move |request| {
        match request {
            Request::SetUpEnvironment { .. } => Some(json(CreatedIn {
                project: koyo_workspace_control::Project {
                    path: in_project.clone(),
                    key: answer_key.clone(),
                    name: answer_name.clone(),
                },
                worktree: making.clone(),
            })),
            Request::FollowWorktrees { .. } | Request::ListWorktrees { .. } => {
                Some(json(Listing {
                    worktrees: listed.clone(),
                    user: None,
                }))
            }
            Request::FollowEnvironment { .. } | Request::SaveEnvironment { .. } => Some(json!({})),
            _ => None,
        }
    });
    let agent = agent_host(&format!("{name}-agent"), works, None);
    let chats = agent.member(BUILDBOX, "buildbox").chats;
    pool(vec![Member { chats, ..member }], cx);
    let dialog = open((window, &shell), &root, cx);
    dialog.update(cx, |dialog, cx| dialog.choose(On::Cloud, cx));
    let ready = |cx: &mut TestAppContext| dialog.read_with(cx, NewWorktreeDialog::setting_up);
    until(cx, "Set Up Environment", |cx| ready(cx).is_some());
    dialog.update(cx, |dialog, cx| {
        dialog.tick(4, false);
        dialog.set_up(cx);
    });
    until(cx, "the sheet", |cx| cx.read(modal::current::<SetUpSheet>).is_some());
    assert!(cx.read(modal::current::<NewWorktreeDialog>).is_none(), "New Worktree closed");
    let sheet = cx.read(modal::current::<SetUpSheet>).unwrap();
    let over = cx.read(modal::window).unwrap();
    cx.update_window(over, |_, window, cx| {
        sheet.update(cx, |sheet, cx| {
            (sheet.words).update(cx, |words, cx| words.set_value(WORDS, window, cx));
            sheet.start(window, cx);
        });
    })
    .unwrap();
    let id = WorktreeId(made.display().to_string());
    let asked = Request::SetUpEnvironment {
        key,
        base: main_branch(),
        from: THIS,
        files: vec![".env".into(), "prod/.env".into()],
    };
    until(cx, "set up on buildbox", |_| there.asked().contains(&asked));
    Rig {
        shell,
        there,
        agent,
        project,
        made,
        id,
        name: named,
    }
}

#[test]
fn the_sheet_says_what_the_agent_does_and_where_and_tells_it_the_persons_words() {
    let setting_up = SetUp {
        key: Seat::here("/Users/me/monorepo").stand_in_key(),
        main: Seat::here("/Users/me/monorepo"),
        name: "monorepo".into(),
        server: (HostId::Member(BUILDBOX), "vmi3823688".into()),
        base: koyo_git::Ref::Local("main".into()),
        files: Vec::new(),
    };
    assert_eq!(title(&setting_up).as_ref(), "Set Up Environment for monorepo");
    assert_eq!(
        body(&setting_up).as_ref(),
        "An agent finds what monorepo needs, writes it in .koyo/ and shows it runs, in a \
         container of its own on vmi3823688. You review it and save it."
    );
    assert_eq!(first_message("monorepo", "  "), "Set up monorepo's environment.");
    assert_eq!(
        first_message("monorepo", "Postgres runs in Docker.\n"),
        "Set up monorepo's environment.\n\nPostgres runs in Docker."
    );
}

#[gpui_kit::test]
fn start_makes_the_worktree_and_starts_its_briefed_chat_told_once_the_container_runs(
    cx: &mut TestAppContext,
) {
    let rig = started("set-up-environment-start", true, cx);
    let shell = rig.shell.clone();
    let selected = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| shell.workspace.branch().map(BranchUnit::seat))
    };
    until(cx, "selected where it's made", |cx| selected(cx) == Some(rig.seat()));
    until(cx, "the sheet closed", |cx| cx.read(modal::current::<SetUpSheet>).is_none());
    let shows = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| shell.right_panel.shows(View::Environment))
    };
    assert!(shows(cx), "the Environment panel open beside it");
    let views = shell.read_with(cx, |shell, _| {
        (shell.workspace.selected_checkout()).map(|at| shell.views_at(at))
    });
    assert_eq!(views, Some(&[View::Environment][..]), "its header's one panel button");
    let followed = Request::FollowEnvironment {
        project: rig.project.clone(),
        worktree: rig.id.clone(),
    };
    until(cx, "the panel follows it", |_| rig.there.asked().contains(&followed));
    rig.tell(nothing_yet());

    until(cx, "its chat made", |_| !rig.agent.of("threads.create").is_empty());
    let made = rig.agent.of("threads.create").remove(0);
    assert_eq!(made["cwd"], rig.made.display().to_string());
    assert_eq!(made["provider"], "claude");
    assert_eq!(made["permission"], "full_access", "it touches nothing outside its container");
    assert_eq!(made["brief"], "environment");
    let thread = ThreadId(MADE.into());
    let chat = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| shell.workspace.find_chat_pane(rig.seat().host, &thread))
    };
    until(cx, "its chat shown", |cx| chat(cx).is_some());
    let made = making(&rig.name);
    until(cx, "its container being made", |cx| rig.said(cx) == Some(made.clone()));
    assert!(rig.agent.of("turns.send").is_empty(), "nothing told while its container is made");

    rig.container(ContainerState::Running);
    until(cx, "told once it runs", |_| !rig.agent.of("turns.send").is_empty());
    let sent = rig.agent.of("turns.send").remove(0);
    assert_eq!(sent["threadId"], MADE);
    let first = format!("Set up {}'s environment.\n\n{WORDS}", rig.name);
    assert_eq!(sent["prompt"]["text"], Value::String(first));
    let working = setting_up(&rig.name);
    until(cx, "the agent at work", |cx| rig.said(cx) == Some(working.clone()));
    let chats = shell.read_with(cx, |shell, _| {
        let unit = shell.workspace.branch();
        let tabs = unit.into_iter().flat_map(|unit| unit.tabs().iter().flat_map(|tab| tab.panes()));
        tabs.filter(|pane| pane.kind() == PaneKind::Chat).count()
    });
    assert_eq!(chats, 1, "the setup's chat, and no other");
}

#[gpui_kit::test]
fn save_saves_to_this_mac_and_send_to_agent_says_what_failed(cx: &mut TestAppContext) {
    let rig = started("set-up-environment-save", false, cx);
    until(cx, "its chat made", |_| !rig.agent.of("threads.create").is_empty());
    let followed = Request::FollowEnvironment {
        project: rig.project.clone(),
        worktree: rig.id.clone(),
    };
    until(cx, "the panel follows it", |_| rig.there.asked().contains(&followed));
    rig.tell(nothing_yet());
    let made = making(&rig.name);
    until(cx, "the panel", |cx| rig.said(cx) == Some(made.clone()));
    rig.container(ContainerState::Running);
    until(cx, "told once it runs", |_| !rig.agent.of("turns.send").is_empty());
    let nothing = (None, None, Vec::new(), None, None);
    until(cx, "nothing written to save", |cx| rig.said(cx) == Some(nothing.clone()));
    rig.tell(Environment {
        written: written(),
        save: Save::Unsaved,
    });
    let done = (None, None, Vec::new(), None, Some(Offer::Save));
    until(cx, "written, the agent done", |cx| rig.said(cx) == Some(done.clone()));

    let panel = rig.panel(cx).unwrap();
    panel.update(cx, EnvironmentPanel::save);
    let saved = Request::SaveEnvironment {
        project: rig.project.clone(),
        worktree: rig.id.clone(),
        to: THIS,
    };
    until(cx, "saved, to this Mac", |_| rig.there.asked().contains(&saved));

    rig.tell(Environment {
        written: written(),
        save: Save::Saving {
            done: vec![SaveStep::Container],
            step: SaveStep::Install,
        },
    });
    let step = |mark, words| Line {
        step: true,
        ..Line::marked(mark, words)
    };
    let saving = (
        None,
        None,
        vec![
            Line::marked(Mark::Working, "Making the environment from scratch"),
            step(Mark::Done, "Making the container"),
            step(Mark::Working, "Installing dependencies"),
        ],
        None,
        None,
    );
    until(cx, "being saved", |cx| rig.said(cx) == Some(saving.clone()));

    let output = "ERR_PNPM_NO_LOCKFILE  Cannot install with \"frozen-lockfile\"";
    rig.tell(Environment {
        written: written(),
        save: Save::Failed {
            done: vec![SaveStep::Container],
            step: SaveStep::Install,
            detail: "install exited with 1".into(),
            output: output.into(),
        },
    });
    let failed = (
        None,
        None,
        vec![
            Line::marked(Mark::Failed, "Making the environment from scratch"),
            step(Mark::Done, "Making the container"),
            step(Mark::Failed, "Installing dependencies"),
            Line::said("Couldn't make the environment: install failed."),
        ],
        Some(output.to_owned()),
        Some(Offer::SendToAgent),
    );
    until(cx, "the save failed", |cx| rig.said(cx) == Some(failed.clone()));
    panel.update(cx, EnvironmentPanel::send_to_agent);
    until(cx, "sent to the agent", |_| rig.agent.of("turns.send").len() == 2);
    let sent = rig.agent.of("turns.send").remove(1);
    assert_eq!(sent["threadId"], MADE);
    let text = to_agent("install exited with 1", output);
    assert_eq!(sent["prompt"]["text"], Value::String(text));
}
