//! The New Worktree dialog: a name, the branch to start from, and whether to work on that
//! branch itself rather than start a new one from it. Underneath the name it shows the branch
//! and the folder creating would make, in the worktrees folder of the host it's made on. With
//! other hosts in the pool, **On** says which host that is: this Mac first and chosen, a host
//! that can't take work dimmed with why (`docs/hosts.md` 6.4). The project's host lists the
//! branches; the host chosen makes the worktree, the base's commits sent to it first when it
//! isn't that one (`create`). The dialog stays open with what it said if making it fails.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, Focusable as _, ScrollHandle,
    SharedString, Subscription, WeakEntity, Window,
};
use koyo_git::{NewWorktree, Ref};

use crate::hosts::Hosts;
use crate::modal;
use crate::place::{HostId, Key, Seat};
use crate::shell::{Shell, moves};

mod create;
mod render;
#[cfg(test)]
mod tests;

pub(crate) use create::{Bases, create, read_branches, request};

const WIDTH: f32 = 480.;
const HEIGHT: f32 = 520.;
/// What **On** adds to it, with other hosts in the pool.
const ON_ROW: f32 = 54.;

/// A host **On** offers: what it's called, and why it can't take work now, if it can't.
pub(crate) struct OnHost {
    pub id: HostId,
    pub name: String,
    pub why: Option<String>,
}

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
    let hosts = on_hosts(cx);
    let height = if hosts.len() > 1 { HEIGHT + ON_ROW } else { HEIGHT };
    modal::open(WIDTH, height, window, cx, |window, cx| {
        let dialog = NewWorktreeDialog::new(shell, (key, project), hosts, behind, window, cx);
        if !name.is_empty() {
            dialog
                .name
                .update(cx, |input, cx| input.set_value(name, window, cx));
        }
        dialog
    });
}

/// The pool's hosts, as **On** offers them.
fn on_hosts(cx: &App) -> Vec<OnHost> {
    let hosts = Hosts::global(cx);
    (moves::hosts(cx).into_iter())
        .map(|(id, why)| OnHost {
            name: hosts.get(&id).map(moves::label).unwrap_or_default(),
            id,
            why,
        })
        .collect()
}

pub(crate) struct NewWorktreeDialog {
    shell: WeakEntity<Shell>,
    /// What the project is known by on every host.
    key: Key,
    /// The project's main checkout on the host its base is read on.
    main: Seat,
    /// The pool's hosts, and the one the worktree is made on.
    hosts: Vec<OnHost>,
    on: HostId,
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
    _subscriptions: [Subscription; 3],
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
        hosts: Vec<OnHost>,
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
        let on = (hosts.iter().find(|host| host.why.is_none())).map_or(project.host, |host| host.id);
        NewWorktreeDialog {
            shell,
            key,
            main: project,
            hosts,
            on,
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
            InputEvent::PressEnter { .. } => self.create(window, cx),
            _ => {}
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

    /// Makes the worktree on `on`, as its pill under **On** does.
    pub(crate) fn choose(&mut self, on: HostId, cx: &mut Context<Self>) {
        self.on = on;
        cx.notify();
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

    /// The request creating would make now, if the dialog is ready to make one.
    fn ready(&self, cx: &App) -> Option<NewWorktree> {
        self.request(cx)
            .filter(|request| !self.creating && !request.slug().is_empty())
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self.ready(cx) else {
            return;
        };
        let project = self.main.clone();
        let (shell, behind) = (self.shell.clone(), self.behind);
        self.creating = true;
        self.error = None;
        cx.notify();
        let creating = if self.on == project.host {
            create(shell, project, request, true, cx)
        } else {
            create::create_on(shell, (self.key.clone(), project), self.on, request, cx)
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
