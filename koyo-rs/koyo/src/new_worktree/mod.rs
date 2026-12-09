//! The New Worktree dialog: a name, the branch to start from, and whether to work on that
//! branch itself rather than start a new one from it. Underneath the name it shows the branch
//! creating would make, and on this Mac the folder, in the worktrees folder there. **On** says
//! where it's made: this Mac, chosen at first, or Cloud, one of the person's Linux servers, in a
//! container of its own (`docs/cloud.md` 6.2, `cloud`). The project's host lists the branches;
//! the host chosen makes the worktree, the base's commits sent to it first when it isn't that
//! one (`create`). The dialog stays open with what it said if making it fails. In Cloud, a base
//! with no environment has **Set Up Environment** in **Create**'s place, which closes the dialog
//! for the sheet that has an agent set one up (`set_up_environment`).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, Focusable as _, ScrollHandle,
    SharedString, Subscription, WeakEntity, Window,
};
use koyo_git::{NewWorktree, Ref};

use crate::hosts::Hosts;
use crate::modal;
use crate::place::{HostId, Key, Seat};
use crate::shell::Shell;
use crate::shell::moves::servers;
use crate::workspace_service;

mod cloud;
mod create;
mod render;
mod set_up_environment;
#[cfg(test)]
mod tests;

pub(crate) use cloud::On;
use cloud::{Files, Primary};
pub(crate) use create::{Bases, create, read_branches, request};
use set_up_environment::SetUp;

const WIDTH: f32 = 480.;
const HEIGHT: f32 = 520.;
/// What **On** adds to it, and **Server** under Cloud.
const ON_ROW: f32 = 54.;

/// Opens the dialog for a new worktree of the project known by `key`, whose base is read on the
/// host of `project`, its main checkout there.
pub fn open(shell: WeakEntity<Shell>, (key, project): (Key, Seat), window: &mut Window, cx: &mut App) {
    open_named(shell, (key, project), "", window, cx);
}

/// Opens the dialog for a new worktree of the project known by `key`, whose base is read on the
/// host of `project`, its name `name` already, as the launcher's Worktree kind hands it over
/// (`docs/sidebar.md` 8).
pub fn open_named(
    shell: WeakEntity<Shell>,
    (key, project): (Key, Seat),
    name: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let behind = window.window_handle();
    let name = name.trim().to_owned();
    modal::open(WIDTH, HEIGHT + ON_ROW, window, cx, |window, cx| {
        let dialog = NewWorktreeDialog::new(shell, (key, project), behind, window, cx);
        if !name.is_empty() {
            dialog
                .name
                .update(cx, |input, cx| input.set_value(name, window, cx));
        }
        dialog
    });
}

pub(crate) struct NewWorktreeDialog {
    shell: WeakEntity<Shell>,
    /// What the project is known by on every host.
    key: Key,
    /// The project's main checkout on the host its base is read on.
    main: Seat,
    /// Where the worktree is made: this Mac, or Cloud.
    on: On,
    /// The server the person picked under Cloud, if they did (`server`).
    picked_server: Option<HostId>,
    /// The files git ignores that a worktree made on a server takes along, ticked or not.
    files: Files,
    project_name: SharedString,
    /// The window the dialog sits over, which hears if creating fails after the dialog was
    /// closed.
    behind: AnyWindowHandle,
    name: Entity<InputState>,
    filter: Entity<InputState>,
    /// The branch to start from, or to work on.
    picked: Option<Ref>,
    /// Work on the picked branch instead of starting a new one from it.
    existing: bool,
    branch_list: ScrollHandle,
    /// What the host said about the project when the dialog opened; unset until it has.
    project: Option<Bases>,
    creating: bool,
    error: Option<SharedString>,
    /// The height the dialog was last fitted to.
    fitted: f32,
    _subscriptions: [Subscription; 5],
}

impl NewWorktreeDialog {
    /// The name in the dialog's field.
    #[cfg(test)]
    pub(crate) fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }

    /// Whether the host said the project's branches, so a name typed makes a worktree.
    #[cfg(feature = "visual-check")]
    pub(crate) fn branches_read(&self) -> bool {
        self.project.is_some()
    }

    /// What the dialog says went wrong, if anything did.
    #[cfg(feature = "visual-check")]
    pub(crate) fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    fn new(
        shell: WeakEntity<Shell>,
        (key, project): (Key, Seat),
        behind: AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let project_name: SharedString = (project.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("What's it for?"));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter branches"));
        name.focus_handle(cx).focus(window, cx);
        let dialog_window = window.window_handle();
        let this = cx.entity().downgrade();
        let _subscriptions = [
            cx.subscribe_in(&name, window, Self::input_event),
            cx.subscribe_in(&filter, window, |this, filter, event, window, cx| {
                if let InputEvent::Change = event {
                    this.filtered(cx);
                }
                Self::input_event(this, filter, event, window, cx);
            }),
            cx.intercept_keystrokes(move |event, window, cx| {
                let keystroke = &event.keystroke;
                let step = match keystroke.key.as_str() {
                    "up" => -1,
                    "down" => 1,
                    _ => return,
                };
                if window.window_handle() != dialog_window || keystroke.modifiers.modified() {
                    return;
                }
                cx.stop_propagation();
                this.update(cx, |this, cx| this.step(step, cx)).ok();
            }),
            cx.observe_global::<Hosts>(|_, cx| cx.notify()),
            workspace_service::observe(cx),
        ];
        let load = read_branches(project.clone(), &project_name, cx);
        cx.spawn(async move |this, cx| {
            let loaded = load.await;
            this.update(cx, |this, cx| {
                match loaded {
                    Ok(project) => {
                        this.picked = project
                            .default
                            .clone()
                            .or(project.branches.first().cloned());
                        this.project = Some(project);
                        this.reveal_picked(cx);
                    }
                    Err(error) => modal::fail(&mut this.error, "read the branches", error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        NewWorktreeDialog {
            shell,
            key,
            main: project,
            on: On::ThisMac,
            picked_server: None,
            files: Files::Unasked,
            project_name,
            behind,
            name,
            filter,
            picked: None,
            existing: false,
            branch_list: ScrollHandle::new(),
            project: None,
            creating: false,
            error: None,
            fitted: HEIGHT + ON_ROW,
            _subscriptions,
        }
    }

    fn input_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => self.go(window, cx),
            _ => {}
        }
    }

    /// What the dialog's main button does: **Create**, or **Set Up Environment**.
    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.primary() {
            Primary::Create => self.create(window, cx),
            Primary::SetUp => self.set_up(cx),
        }
    }

    /// The branches the filter leaves, in the order git listed them.
    fn shown(&self, cx: &App) -> Vec<&Ref> {
        let filter = self.filter.read(cx).value().trim().to_lowercase();
        let Some(project) = &self.project else {
            return Vec::new();
        };
        project
            .branches
            .iter()
            .filter(|branch| branch.to_string().to_lowercase().contains(&filter))
            .collect()
    }

    /// Keeps a branch picked as the filter changes: the picked one while it's shown, the first
    /// one shown otherwise.
    fn filtered(&mut self, cx: &mut Context<Self>) {
        let shown = self.shown(cx);
        let hidden = self
            .picked
            .as_ref()
            .is_none_or(|picked| !shown.contains(&picked));
        if hidden && let Some(first) = shown.first() {
            self.picked = Some((*first).clone());
        }
        self.reveal_picked(cx);
    }

    /// Picks the branch `step` places down the list from the picked one.
    fn step(&mut self, step: isize, cx: &mut Context<Self>) {
        let shown = self.shown(cx);
        let Some(last) = shown.len().checked_sub(1) else {
            return;
        };
        let next = match self.picked_index(&shown) {
            Some(current) => current.saturating_add_signed(step).min(last),
            None => 0,
        };
        self.picked = Some(shown[next].clone());
        self.branch_list.scroll_to_item(next);
        cx.notify();
    }

    /// Where the picked branch is among those `shown`.
    fn picked_index(&self, shown: &[&Ref]) -> Option<usize> {
        let picked = self.picked.as_ref()?;
        shown.iter().position(|branch| *branch == picked)
    }

    fn reveal_picked(&self, cx: &App) {
        if let Some(index) = self.picked_index(&self.shown(cx)) {
            self.branch_list.scroll_to_item(index);
        }
    }

    /// The request the dialog's fields make, if they make one.
    fn request(&self, cx: &App) -> Option<NewWorktree> {
        let project = self.project.as_ref()?;
        Some(request(
            self.name.read(cx).value().to_string(),
            self.picked.clone()?,
            self.existing,
            project.prefix.clone(),
            project.folder.clone(),
        ))
    }

    /// The request creating would make now, if the dialog is ready to make one: named, with a
    /// host to make it on, and in Cloud a base with an environment and the files offered.
    fn ready(&self, cx: &App) -> Option<NewWorktree> {
        let placed = self.host_on(cx).is_some()
            && self.primary() == Primary::Create
            && (!self.carries_files(cx) || self.files_offered());
        self.request(cx)
            .filter(|request| placed && !self.creating && !request.slug().is_empty())
    }

    /// What **Set Up Environment** hands its sheet now, if the dialog is ready to: in Cloud, a
    /// server to make it on, a base with no environment, and the files offered.
    fn setting_up(&self, cx: &App) -> Option<SetUp> {
        let ready = self.primary() == Primary::SetUp
            && !self.creating
            && (!self.carries_files(cx) || self.files_offered());
        let (base, server) = (self.picked.clone()?, self.server(cx)?);
        let named = (servers(&HostId::This, cx).into_iter())
            .find(|listed| listed.id == server)?
            .name;
        let files = if self.carries_files(cx) { self.ticked() } else { Vec::new() };
        ready.then(|| SetUp {
            key: self.key.clone(),
            main: self.main.clone(),
            name: self.project_name.clone(),
            server: (server, named),
            base,
            files,
        })
    }

    /// **Set Up Environment**: closes the dialog for the sheet that has an agent set the
    /// project's environment up.
    fn set_up(&mut self, cx: &mut Context<Self>) {
        let Some(setting_up) = self.setting_up(cx) else {
            return;
        };
        let shell = self.shell.clone();
        let opened = self.behind.update(cx, |_, window, cx| {
            set_up_environment::open(shell, setting_up, window, cx);
        });
        opened.ok();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(request), Some(on)) = (self.ready(cx), self.host_on(cx)) else {
            return;
        };
        let files = if self.carries_files(cx) { self.ticked() } else { Vec::new() };
        let project = self.main.clone();
        let (shell, behind) = (self.shell.clone(), self.behind);
        self.creating = true;
        self.error = None;
        cx.notify();
        let creating = if on == project.host {
            create(shell, project, request, true, cx)
        } else {
            create::create_on(shell, (self.key.clone(), project), (on, files), request, cx)
        };
        cx.spawn_in(window, async move |this, cx| {
            let Err(error) = creating.await else {
                this.update_in(cx, |_, window, cx| modal::dismiss(window, cx))
                    .ok();
                return;
            };
            let shown = this.update(cx, |this, cx| {
                this.creating = false;
                modal::fail(&mut this.error, "create the worktree", error.clone());
                cx.notify();
            });
            if shown.is_err() {
                behind
                    .update(cx, |_, window, cx| {
                        modal::alert("Couldn't create the worktree", error, window, cx);
                    })
                    .ok();
            }
        })
        .detach();
    }
}
