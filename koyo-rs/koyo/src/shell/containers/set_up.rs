//! The chat whose agent sets a project's environment up (`docs/cloud.md` 4.2 step 3), as Set Up
//! Environment starts it once its worktree is made: in the worktree's container, on Claude with
//! full access, as it touches nothing outside its container, and briefed with Koyo's setup
//! brief, which its host gives each of its sessions; shown at once beside the Environment panel,
//! and told what to set up, with the person's words, once the container runs. The panel knows it
//! as the chat its host lists in the worktree with that brief (`setup_agent`), beside whether the
//! container is being made (`setup`), and has the window say a failed save to it (**Send to
//! Agent**), and says what couldn't be said; and once a save ends saved, the window asks whether
//! to merge it into the project's default branch on this Mac, as the panel asks it to.

use std::convert::Infallible;

use gpui_kit::{AnyWindowHandle, App, Context, Entity};
use koyo_agent::client::ClientError;
use koyo_agent::ids::{MessageId, ThreadId};
use koyo_agent::methods::{Catalog, Delivery};
use koyo_agent::model::{Brief, Mode, Prompt, Status, Thread};
use koyo_workspace_control::{ContainerState, ENVIRONMENT_BRANCH};

use super::Opening;
use crate::chat::chosen::Settings;
use crate::chat::start::{Unstarted, start};
use crate::modal;
use crate::place::{Seat, WorktreeId};
use crate::projects::WorktreeRead;
use crate::providers::CLAUDE;
use crate::right_panel::environment::{Agent, EnvironmentEvent, EnvironmentPanel, Setup};
use crate::settings;
use crate::shell::{Shared, Shell};

impl Shell {
    /// Shows the worktree `made`, which an agent sets the project's environment up in, as its
    /// server listed it in `read`, in the project whose main checkout there is `project`:
    /// selected in the window, its Environment panel open, and its chat started at once, told
    /// `first` once its container runs. Why the chat couldn't be started is said over `over`.
    pub(crate) fn show_set_up(
        &mut self,
        (project, made): (&Seat, &WorktreeId),
        read: WorktreeRead,
        first: String,
        over: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let by = self.win;
        let seat = self.shared.update(cx, |shared, cx| {
            shared.show_worktrees_on(project, read, cx);
            if !shared.workspace.select_worktree(by, made) {
                return None;
            }
            cx.notify();
            let (at, branch) = shared.workspace.unit_of(made)?;
            Some(shared.workspace.projects[at].branches[branch].seat())
        });
        let Some(seat) = seat else {
            return;
        };
        self.show_environment(seat.clone(), cx);
        let chats = self.shared.read(cx).chats_on(&seat.host).cloned();
        let chat_effort = settings::get(cx).chat_effort;
        let made = made.clone();
        let shared = self.shared.downgrade();
        cx.spawn(async move |_, cx| {
            let full_access = Settings {
                permission: Some(Mode::FullAccess),
                ..Settings::for_provider(CLAUDE)
            };
            let choose =
                |catalog: &Catalog| Ok::<_, Infallible>(full_access.settled(catalog, chat_effort));
            let brief = Some(Brief::Environment);
            let started = match &chats {
                Some(chats) => start(chats, (CLAUDE, &seat.path), choose, brief, cx).await,
                None => Err(Unstarted::Catalog(ClientError::Closed)),
            };
            match started {
                Ok((thread, _)) => {
                    let started = |shared: &mut Shared, cx: &mut Context<Shared>| {
                        shared.set_up_started(&seat, made, thread, first, cx);
                    };
                    shared.update(cx, started).ok();
                }
                Err(Unstarted::Catalog(error) | Unstarted::Made(error)) => {
                    let said = |_, window: &mut gpui_kit::Window, cx: &mut App| {
                        modal::alert("Couldn't start the agent", error.to_string(), window, cx);
                    };
                    over.update(cx, said).ok();
                }
                Err(Unstarted::Chosen(never)) => match never {},
            }
        })
        .detach();
    }
}

impl Shared {
    /// The setup's chat `thread`, just made in the worktree `made` at `seat`: shown beside its
    /// Environment panel, and told `first` once the container runs.
    fn set_up_started(
        &mut self,
        seat: &Seat,
        made: WorktreeId,
        thread: Thread,
        first: String,
        cx: &mut Context<Self>,
    ) {
        self.add_chat(seat, thread.id.clone(), &thread.provider, true, cx);
        let prompt = Prompt {
            message_id: MessageId::fresh(),
            text: first,
            attachments: Vec::new(),
        };
        let opening = Opening::Send {
            thread: thread.id,
            prompt,
        };
        self.once_running(made, opening, cx);
    }

    /// Says `prompt` to the chat `thread` on the host of the worktree at `seat`, whose agent sets
    /// the environment up there; its Environment panel says why if it couldn't be said.
    pub(super) fn tell_agent(
        &mut self,
        seat: &Seat,
        thread: &ThreadId,
        prompt: Prompt,
        cx: &mut Context<Self>,
    ) {
        let Some(chats) = self.chats_on(&seat.host) else {
            return;
        };
        let telling = chats.read(cx).send(thread, prompt, Delivery::Auto);
        let seat = seat.clone();
        cx.spawn(async move |shared, cx| {
            if let Err(error) = telling.await {
                let why = format!("Couldn't tell the agent: {error}");
                shared
                    .update(cx, |shared, cx| shared.environment_failed(&seat, why, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// What the app does with what an Environment panel asks: **Send to Agent** says a failed
    /// save to the agent's chat as the person's message.
    pub(crate) fn environment_event(
        &mut self,
        panel: &Entity<EnvironmentPanel>,
        event: &EnvironmentEvent,
        cx: &mut Context<Self>,
    ) {
        let (thread, text) = match event {
            EnvironmentEvent::SendToAgent { thread, text } => (thread, text),
            EnvironmentEvent::AskToMerge { into, over } => {
                ask_to_merge(panel, into, *over, cx);
                return;
            }
        };
        let seat = panel.read(cx).place().seat.clone();
        let prompt = Prompt {
            message_id: MessageId::fresh(),
            text: text.clone(),
            attachments: Vec::new(),
        };
        self.tell_agent(&seat, thread, prompt, cx);
    }

    /// How the setup of the environment in the worktree at `seat` stands: whether its container
    /// is being made, as its server lists it, and its agent.
    pub(crate) fn setup(&self, seat: &Seat, cx: &App) -> Setup {
        let unit = (self.workspace.unit_at(seat))
            .map(|(project, branch)| &self.workspace.projects[project].branches[branch]);
        let container = unit.and_then(|unit| unit.container.as_ref());
        Setup {
            making: matches!(container, Some(ContainerState::Working { .. })),
            agent: self.setup_agent(seat, cx),
        }
    }

    /// The agent setting the environment up in the worktree at `seat`: the chat its host lists
    /// there as made with the setup brief, the latest if there are more, and whether it's at
    /// work, as that host last said.
    fn setup_agent(&self, seat: &Seat, cx: &App) -> Option<Agent> {
        let chats = self.chats_on(&seat.host)?.read(cx);
        let listed = chats.latest_first(Some(&seat.path));
        let setup = (listed.into_iter()).find(|chat| chat.brief == Some(Brief::Environment))?;
        Some(Agent {
            thread: setup.id.clone(),
            working: setup.status == Status::Working,
        })
    }
}

/// Asks over the window `over` whether to merge what `panel`'s environment saved into `into` on
/// this Mac, once the window's done with what it's doing: **Merge** has `panel` merge it, **Not
/// now** leaves it to `panel`'s **Merge into main**.
fn ask_to_merge(
    panel: &Entity<EnvironmentPanel>,
    into: &str,
    over: AnyWindowHandle,
    cx: &mut Context<Shared>,
) {
    let question = modal::Confirm {
        title: format!("Merge the environment into {into}?"),
        text: format!(
            "It merges {ENVIRONMENT_BRANCH} into {into} on this Mac. Pushing {into} stays yours."
        ),
        yes: "Merge",
        no: "Not now",
        tone: modal::Tone::Primary,
    };
    let panel = panel.downgrade();
    let merge = move |cx: &mut App| {
        panel.update(cx, EnvironmentPanel::merge).ok();
    };
    cx.spawn(async move |_, cx| {
        (over.update(cx, |_, window, cx| modal::confirm(question, merge, window, cx))).ok();
    })
    .detach();
}
