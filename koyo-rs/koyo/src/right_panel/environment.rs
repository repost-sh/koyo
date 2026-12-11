//! The Environment panel (`docs/cloud.md` 4.2 step 4, 6.3), beside the chat of a worktree in
//! Cloud whose agent sets its project's environment up on `koyo/environment`: what the checkout's
//! `.koyo/` holds and what it makes of the project as the server follows it
//! (`environment.follow`), section by section, its Nix, dependencies, services, install and start
//! (`shown`), each as soon as it's known, and how it stands. Its container being made, or its
//! agent at work, said beside a spinner; done with **Save**, once there's a `.koyo/koyo.yml`;
//! being saved from scratch, a checklist of the steps it took and the one it's at
//! (`crate::checklist`); saved; or that checklist with an X on the step that failed, what failed
//! and its output under it, and **Send to Agent**, which puts the failure in the setup's chat as
//! the person's message. The window tells it whether the worktree's container is being made, as
//! the server lists it, and its setup's chat: the one its server's agent host lists in the
//! worktree as made with the setup brief, so a window opened again finds it too. **Save** has the
//! server save it, this Mac taking its branch. The window hears each change over the server's
//! connection (`projects/listing.rs`), and follows each panel again once that connection is back.
//! How it looks is `render`'s.

mod render;
mod shown;
#[cfg(test)]
mod tests;
#[cfg(feature = "visual-check")]
pub(crate) mod visual;

use std::path::{Path, PathBuf};

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, FocusHandle, SharedString, Subscription,
};
use koyo_agent::protocol::ids::ThreadId;
use koyo_git::Head;
use koyo_workspace_control::{
    ContainerState, ENVIRONMENT_BRANCH, Environment, FollowedEnvironment, Save, SaveFailure,
    SaveStep, Setting, Signature,
};

use super::follow::focus_once;
use super::side::Side;
use super::{RightPanel, View};
use crate::blocking::{self, Blocking};
use crate::checklist::{self, Line, Mark};
use crate::hosts::{Host, Hosts};
use crate::place::{HostId, Seat, WorktreeId};
use crate::shell::Shell;
use crate::workspace_service::{self, on_host, wire};
use shown::{Shown, shown};

/// Whether a worktree whose container is `container`, none for a folder, checked out at `head`,
/// is one in Cloud an agent sets its project's environment up in: in a container, on
/// `koyo/environment`.
pub(crate) fn sets_up(container: Option<&ContainerState>, head: &Head) -> bool {
    container.is_some() && head.branch() == Some(ENVIRONMENT_BRANCH)
}

/// The worktree a panel is of: where it is, the project's main checkout on its server, what
/// it's known by, the project's name, as a save's steps say it, and its main checkout on this
/// Mac, where git says who a save's commit is by: none when this Mac doesn't hold it.
pub(crate) struct Place {
    pub seat: Seat,
    pub project: PathBuf,
    pub worktree: WorktreeId,
    pub name: SharedString,
    pub here: Option<PathBuf>,
}

/// The chat whose agent sets the environment up, and whether that agent is at work now, as its
/// host last said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Agent {
    pub thread: ThreadId,
    pub working: bool,
}

/// How the worktree's setup stands, as the window knows it: whether its container is being made,
/// as its server lists it, and the agent setting its environment up, once its host listed its
/// chat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Setup {
    pub making: bool,
    pub agent: Option<Agent>,
}

impl Setup {
    /// The setup under way, as the window knows it: its container being made, or else its agent
    /// at work; none once neither is.
    pub(crate) fn setting(&self) -> Option<Setting> {
        if self.making {
            Some(Setting::Container)
        } else if self.agent.as_ref().is_some_and(|agent| agent.working) {
            Some(Setting::Agent)
        } else {
            None
        }
    }
}

/// What the panel asks of the window.
pub(crate) enum EnvironmentEvent {
    /// Say `text` to the agent's chat `thread`, as the person's message.
    SendToAgent { thread: ThreadId, text: String },
}

/// What the panel offers to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Offer {
    Save,
    SendToAgent,
}

impl Offer {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Offer::Save => "Save",
            Offer::SendToAgent => "Send to Agent",
        }
    }
}

/// What the panel says of an environment (6.3).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Said<'a> {
    /// How the setup stands while it's under way, said first, beside a spinner, as its worktree's
    /// row says it ([`Setting::sentence`]): "Making monorepo's container", "Setting up monorepo's
    /// environment".
    pub working: Option<String>,
    /// What's written, each section as soon as it's known.
    pub written: Shown<'a>,
    /// A save under way, or one that failed, and its steps: "Making the environment from
    /// scratch", and under it "Installing dependencies"; under a failed one, what failed,
    /// "Couldn't make the environment: install failed.", as the sheet says why a server isn't
    /// ready.
    pub checklist: Vec<Line>,
    /// How it stands otherwise: "Saved on koyo/environment. …".
    pub sentence: Option<String>,
    /// What the part of the project's a save failed at printed last, when it printed anything.
    pub output: Option<&'a str>,
    pub offer: Option<Offer>,
}

/// What the panel says of `environment` in the project called `project`, its `setup` as the
/// window knows it: its container being made, or its agent at work, and what's known so far;
/// what's written, and **Save** once there's a `.koyo/koyo.yml` to save; being saved, its steps
/// under way and done; saved; or those steps, the one that failed marked so, and what failed:
/// Koyo's own work, why, alone; or the project's, its output when it printed any, to send to the
/// agent, which can mend it.
pub(crate) fn said<'a>(environment: &'a Environment, setup: &Setup, project: &str) -> Said<'a> {
    let said = Said {
        working: None,
        written: shown(&environment.written, project),
        checklist: Vec::new(),
        sentence: None,
        output: None,
        offer: None,
    };
    match &environment.save {
        Save::Saving { done, step } => Said {
            checklist: saving(Mark::Working, done, *step, project),
            ..said
        },
        Save::Failed { done, step, failure } => {
            let mut checklist = saving(Mark::Failed, done, *step, project);
            checklist.extend(environment.save.sentence().map(Line::said));
            let (output, offer) = match failure {
                SaveFailure::Koyo { .. } => (None, None),
                SaveFailure::Project { output, .. } => {
                    let printed = (!output.is_empty()).then_some(output.as_str());
                    (printed, setup.agent.as_ref().map(|_| Offer::SendToAgent))
                }
            };
            Said {
                checklist,
                output,
                offer,
                ..said
            }
        }
        Save::Saved => Said {
            sentence: environment.save.sentence(),
            ..said
        },
        Save::Unsaved => match setup.setting() {
            Some(setting) => Said {
                working: Some(setting.sentence(project)),
                ..said
            },
            None => Said {
                offer: environment.written.tree.as_ref().map(|_| Offer::Save),
                ..said
            },
        },
    }
}

/// A save of the project called `project`'s environment, under way or failed as `mark` says,
/// over its steps: those it took, `done`, then `step`, marked as the save is.
fn saving(mark: Mark, done: &[SaveStep], step: SaveStep, project: &str) -> Vec<Line> {
    let done = done.iter().map(|step| step.working(project));
    checklist::task(Save::making(), mark, done, Some(step.working(project)))
}

/// What **Send to Agent** says to the agent of a save that failed as `detail` says, after
/// printing `output`: "Saving the environment failed: install exited with 1." and the output,
/// fenced as it printed it.
pub(crate) fn to_agent(detail: &str, output: &str) -> String {
    let longest = (output.split(|c| c != '`')).map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("Saving the environment failed: {detail}.\n\n{fence}\n{output}\n{fence}")
}

/// Whom git commits as in the checkout `here` on this Mac, as the server takes it: refused in
/// git's words when git can't say who.
fn signature(here: &Path, _: Blocking<'_>) -> Result<Signature, String> {
    let by = koyo_git::Signature::of(&koyo_git::Place::Here, here);
    by.map(wire::signature).map_err(|error| error.message)
}

pub(crate) struct EnvironmentPanel {
    place: Place,
    /// What the checkout's `.koyo/` holds and its save, as the server last said: none before it
    /// first did.
    environment: Option<Environment>,
    /// How its setup stands, as the window last told it.
    setup: Setup,
    /// Whether **Save** was pressed and the server hasn't answered yet.
    saving: bool,
    /// What went wrong last: following it, saving it, or telling the agent.
    error: Option<SharedString>,
    focus: FocusHandle,
}

impl EventEmitter<EnvironmentEvent> for EnvironmentPanel {}

impl EnvironmentPanel {
    /// The panel of the worktree at `place`, following its environment from now on.
    pub(crate) fn new(place: Place, cx: &mut Context<Self>) -> Self {
        let mut panel = EnvironmentPanel {
            place,
            environment: None,
            setup: Setup::default(),
            saving: false,
            error: None,
            focus: cx.focus_handle(),
        };
        panel.follow(cx);
        panel
    }

    /// Has the server follow the environment: it tells what it holds as soon as it's read, then
    /// each change to it from then on (`heard`).
    pub(crate) fn follow(&mut self, cx: &mut Context<Self>) {
        let (project, worktree) = (self.place.project.clone(), self.place.worktree.clone());
        let following = on_host(&self.place.seat.host, cx, move |client| {
            client.follow_environment(&project, &worktree)
        });
        cx.spawn(async move |this, cx| {
            let followed = following.await;
            this.update(cx, |this, cx| {
                match followed {
                    Ok(()) => this.error = None,
                    Err(error) => this.failed(format!("Couldn't read the environment: {error}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The server said the environment is `environment` now.
    pub(crate) fn heard(&mut self, environment: Environment, cx: &mut Context<Self>) {
        self.environment = Some(environment);
        cx.notify();
    }

    /// **Save**: has the server save the environment as it's written, from scratch, its commit by
    /// whom git commits as in the project's checkout on this Mac, its branch taken by this Mac.
    /// Refused before the server's asked, in git's words, when git can't say who that is. How it
    /// goes, the server tells as it follows it.
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        let hosts = Hosts::global(cx);
        let to = hosts.key_of(&HostId::This);
        let workspace = hosts.get(&self.place.seat.host).and_then(Host::workspace).cloned();
        let (Some(to), Some(client)) = (to, workspace) else {
            self.failed(workspace_service::unreached());
            cx.notify();
            return;
        };
        let Some(here) = self.place.here.clone() else {
            let name = &self.place.name;
            self.failed(format!("Couldn't save the environment: this Mac doesn't hold {name}."));
            cx.notify();
            return;
        };
        let (project, worktree) = (self.place.project.clone(), self.place.worktree.clone());
        let saving = blocking::spawn(cx.background_executor(), move |may| {
            let by = signature(&here, may)?;
            (client.save_environment(&project, &worktree, to, by)).map_err(|error| error.to_string())
        });
        self.saving = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let saved = saving.await;
            this.update(cx, |this, cx| {
                this.saving = false;
                if let Err(error) = saved {
                    this.failed(format!("Couldn't save the environment: {error}"));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// **Send to Agent**: asks the window to say what of the project's failed, and its output,
    /// to the agent.
    pub(crate) fn send_to_agent(&mut self, cx: &mut Context<Self>) {
        let failed = self.environment.as_ref().map(|environment| &environment.save);
        let Some(Save::Failed {
            failure: SaveFailure::Project { detail, output },
            ..
        }) = failed
        else {
            return;
        };
        let Some(agent) = &self.setup.agent else {
            return;
        };
        let text = to_agent(detail, output);
        let thread = agent.thread.clone();
        self.error = None;
        cx.emit(EnvironmentEvent::SendToAgent { thread, text });
        cx.notify();
    }

    /// Says `error` as what went wrong last, and notes it in the log.
    pub(crate) fn failed(&mut self, error: String) {
        log::warn!("{error}");
        self.error = Some(error.into());
    }

    /// What it's of.
    pub(crate) fn place(&self) -> &Place {
        &self.place
    }

    /// What went wrong last, as it says it.
    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Notes that its setup stands as `setup` says now.
    fn set_setup(&mut self, setup: Setup, cx: &mut Context<Self>) {
        if self.setup != setup {
            self.setup = setup;
            cx.notify();
        }
    }

    /// What it says now, once the server said what's written.
    pub(crate) fn said(&self) -> Option<Said<'_>> {
        let environment = self.environment.as_ref()?;
        Some(said(environment, &self.setup, &self.place.name))
    }
}

/// An Environment panel the window holds, and its asking the window.
pub(crate) struct Held {
    pub panel: Entity<EnvironmentPanel>,
    _told: Subscription,
}

impl RightPanel {
    /// The selected worktree's Environment panel, once it's made.
    pub(super) fn environment(&self) -> Option<&Held> {
        self.environments.get(self.selected.as_ref()?)
    }

    /// The Environment panel of the worktree at `seat`, once it's made.
    #[cfg(test)]
    pub(crate) fn environment_at(&self, seat: &Seat) -> Option<&Entity<EnvironmentPanel>> {
        self.environments.get(seat).map(|held| &held.panel)
    }
}

impl Shell {
    /// Points the Environment panel of the worktree at `seat`, selected, as `side` says: made
    /// now if it's open and isn't, told how its setup stands, and given the keyboard if `focus`.
    pub(super) fn follow_environment(
        &mut self,
        seat: &Seat,
        side: Side,
        mut focus: bool,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let open = side.open && side.view == View::Environment;
        let panel = if open {
            self.environment_panel(seat, cx)
        } else {
            (self.right_panel.environments.get(seat)).map(|held| held.panel.clone())
        };
        let Some(panel) = panel else {
            return;
        };
        let setup = self.setup(seat, cx);
        panel.update(cx, |panel, cx| panel.set_setup(setup, cx));
        if open {
            let handle = panel.read(cx).focus.clone();
            focus_once(&mut focus, &handle, window, cx);
        }
    }

    /// The Environment panel of the worktree at `seat`, made now if it isn't, which follows its
    /// environment on its server from then on, the server's agent host reached to list its
    /// setup's chat: none for a worktree not listed, or of a project its server doesn't hold.
    fn environment_panel(
        &mut self,
        seat: &Seat,
        cx: &mut Context<Self>,
    ) -> Option<Entity<EnvironmentPanel>> {
        if let Some(held) = self.right_panel.environments.get(seat) {
            return Some(held.panel.clone());
        }
        let (project, branch) = self.workspace.unit_at(seat)?;
        let project = &self.workspace.projects[project];
        let place = Place {
            seat: seat.clone(),
            project: project.part(&seat.host)?.seat.path.clone(),
            worktree: project.branches[branch].id.clone(),
            name: project.name.clone(),
            here: project.here().map(|here| here.path.clone()),
        };
        self.reach_chats(&seat.host, cx);
        let panel = cx.new(|cx| EnvironmentPanel::new(place, cx));
        let _told = cx.subscribe(&panel, |shell, panel, event, cx| {
            shell.environment_event(&panel, event, cx);
        });
        let held = Held {
            panel: panel.clone(),
            _told,
        };
        self.right_panel.environments.insert(seat.clone(), held);
        Some(panel)
    }

    /// Takes in what a followed environment is now, as its server told.
    pub(crate) fn hear_environment(
        &mut self,
        followed: FollowedEnvironment,
        cx: &mut Context<Self>,
    ) {
        let Some((project, branch)) = self.workspace.unit_of(&followed.worktree) else {
            return;
        };
        let seat = self.workspace.projects[project].branches[branch].seat();
        if let Some(held) = self.right_panel.environments.get(&seat) {
            (held.panel).update(cx, |panel, cx| panel.heard(followed.environment, cx));
        }
    }

    /// Follows the environment of each Environment panel of a worktree on `host` again, as the
    /// window's connection to its service is back.
    pub(crate) fn follow_environments_on(&mut self, host: HostId, cx: &mut Context<Self>) {
        for (seat, held) in &self.right_panel.environments {
            if seat.host == host {
                held.panel.update(cx, EnvironmentPanel::follow);
            }
        }
    }

    /// Opens the Environment panel of the worktree at `seat`, as Set Up Environment does once
    /// it's made.
    pub(crate) fn show_environment(&mut self, seat: Seat, cx: &mut Context<Self>) {
        self.set_side(seat, true, Some(View::Environment), cx);
    }

    /// Has the Environment panel of the worktree at `seat` say `error`.
    pub(crate) fn environment_failed(
        &mut self,
        seat: &Seat,
        error: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = self.environment_panel(seat, cx) {
            panel.update(cx, |panel, cx| {
                panel.failed(error);
                cx.notify();
            });
        }
    }
}
