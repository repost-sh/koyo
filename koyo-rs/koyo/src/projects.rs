//! The projects and their worktrees in the window, as their hosts' workspace services list them
//! (`listing`): added on this machine through its own, taken out through each host's, each
//! project's worktrees followed, and the window's order of them kept in their spaces. No command
//! adds a project on another host (`docs/hosts.md` H1). The menus and actions of a project's and
//! a checkout's rows.

use std::path::{Path, PathBuf};

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{
    Action, AnyWindowHandle, App, ClipboardItem, Context, Div, InteractiveElement as _,
    PathPromptOptions, Task, WeakEntity, Window, actions,
};
use koyo_workspace_control::ClientError;

use crate::blocking;
use crate::browser::BrowserView;
use crate::hosts::{Host, Hosts};
use crate::model::Spot;
use crate::place::{HostId, Key, Listed, Seat, WorktreeId};
use crate::settings;
use crate::shell::containers::{Opening, RestartContainer};
use crate::shell::{Shared, Shell};
use crate::workspace_service;
use crate::{delete_worktree, modal, new_worktree};

mod listing;
#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "visual-check"))]
pub use listing::read_worktrees;
pub use listing::WorktreeRead;

actions!(projects, [AddProject, NewWorktree]);

/// Starts a worktree of the project with this key, on the host that holds it: this machine when
/// it does, else the first host that does (`docs/hosts.md` 6.4).
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct NewWorktreeIn(pub Key);

/// Takes the project with this key out of the sidebar, and off every host that holds it.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct RemoveProject(pub Key);

/// Asks to stop every terminal of the worktree, on its host.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct StopTerminals(pub WorktreeId);

/// Asks to delete the worktree, through its host.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct DeleteWorktree(pub WorktreeId);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct RevealInFinder(pub PathBuf);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct CopyPath(pub PathBuf);

/// Moves the project with this key to the space with the id given, and shows that space.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct MoveProject(pub Key, pub u64);

/// Makes a space and moves the project with this key into it, shown.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct MoveProjectToNewSpace(pub Key);

/// The menu a project's row opens, for the project `project`, whose main checkout on this
/// machine, if it has one here, is at `here`: Move to Space first, then what any project's menu
/// offers.
pub fn project_menu(project: &Key, here: Option<&Path>, cx: &App) -> NativeMenu {
    let menu = NativeMenu::new()
        .submenu("Move to Space", move_to_space(project, cx))
        .separator();
    project_items(menu, (project, here), cx)
}

/// Where `project` can move (`docs/layout.md`, Moving a project to another space): the spaces,
/// the one it's in checked, then a new space.
pub fn move_to_space(project: &Key, cx: &App) -> NativeMenu {
    let settings = settings::get(cx);
    let owned = || project.clone();
    (settings.spaces.iter())
        .fold(NativeMenu::new(), |menu, space| {
            menu.menu_with_check(
                space.name.clone(),
                space.holds(project),
                Box::new(MoveProject(owned(), space.id)),
            )
        })
        .separator()
        .menu("New Space", Box::new(MoveProjectToNewSpace(owned())))
}

/// What any project's menu offers, after `menu`'s own items, for `project`, whose main checkout
/// on this machine, if it has one here, is at `here`: the profile its pages use; a new worktree,
/// which a host's service makes; on this machine the folder's items, which need its files; and
/// removing it.
pub fn project_items(
    menu: NativeMenu,
    (project, here): (&Key, Option<&Path>),
    cx: &App,
) -> NativeMenu {
    let mut menu = menu.submenu("Set Profile", crate::browser::profiles::menu(project, cx));
    menu = menu.menu("New Worktree", Box::new(NewWorktreeIn(project.clone())));
    if let Some(path) = here {
        menu = path_items(menu.separator(), path);
    }
    (menu.separator()).menu("Remove Project", Box::new(RemoveProject(project.clone())))
}

/// The menu the row of the worktree `at`, checked out at `seat`, opens: the folder's items on
/// this machine, which need its files, and what its host does: restarting its container, when
/// `restart` as it's in one (`docs/cloud.md` 6.1), and moving it to another host by `move_to`
/// when it can (`docs/hosts.md` 6.2). Git can't delete a main checkout.
pub fn worktree_menu(
    (at, seat): (&WorktreeId, &Seat),
    is_main: bool,
    terminals: bool,
    restart: bool,
    move_to: Option<NativeMenu>,
) -> NativeMenu {
    let mut menu = match seat.local() {
        Some(path) => path_items(NativeMenu::new(), path).separator(),
        None => NativeMenu::new(),
    };
    if terminals {
        menu = (menu.menu("Stop Terminals", Box::new(StopTerminals(at.clone())))).separator();
    }
    if is_main {
        return menu;
    }
    if restart {
        let restart = Box::new(RestartContainer(at.clone()));
        menu = menu.menu("Restart Container", restart).separator();
    }
    if let Some(hosts) = move_to {
        menu = menu.submenu("Move to", hosts).separator();
    }
    menu.menu("Delete Worktree", Box::new(DeleteWorktree(at.clone())))
}

/// What any folder's menu offers.
pub fn path_items(menu: NativeMenu, path: &Path) -> NativeMenu {
    menu.menu(
        "Reveal in Finder",
        Box::new(RevealInFinder(path.to_owned())),
    )
    .menu("Copy Path", Box::new(CopyPath(path.to_owned())))
}

/// Asks the user for a folder, `prompt` naming the button that picks it.
pub fn pick_folder(
    prompt: &'static str,
    cx: &mut App,
) -> impl Future<Output = Option<PathBuf>> + use<> {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(prompt.into()),
    });
    async move { picked.await.ok()?.ok()??.into_iter().next() }
}

/// Has the shell's root handle the project and worktree actions.
pub fn handle_actions(root: Div, cx: &mut Context<Shell>) -> Div {
    root.on_action(cx.listener(|this, _: &AddProject, window, cx| this.add_project(window, cx)))
        .on_action(cx.listener(|this, _: &NewWorktree, window, cx| {
            let shown = this.shared.read(cx).workspace.project(this.win);
            if let Some(project) = shown.map(|project| project.key.clone()) {
                this.new_worktree_in(&project, window, cx);
            }
        }))
        .on_action(
            cx.listener(|this, NewWorktreeIn(project): &NewWorktreeIn, window, cx| {
                this.new_worktree_in(project, window, cx);
            }),
        )
        .on_action(
            cx.listener(|this, DeleteWorktree(at): &DeleteWorktree, window, cx| {
                this.ask_to_delete_worktree(at.clone(), window, cx);
            }),
        )
        .on_action(
            cx.listener(|this, StopTerminals(at): &StopTerminals, window, cx| {
                this.stop_terminals_of(at, window, cx);
            }),
        )
        .on_action(
            cx.listener(|this, RemoveProject(project): &RemoveProject, window, cx| {
                this.ask_to_remove_project(project.clone(), window.window_handle(), cx);
            }),
        )
        .on_action(
            cx.listener(|_, RevealInFinder(path): &RevealInFinder, _, cx| cx.reveal_path(path)),
        )
        .on_action(cx.listener(|_, CopyPath(path): &CopyPath, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
        }))
}

/// `path` as the user would type it, with `~` for their home folder.
pub fn display_path(path: &Path) -> String {
    let home = koyo_daemon::home_dir().ok().flatten();
    match home.and_then(|home| path.strip_prefix(home).ok().map(Path::to_owned)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

impl settings::BranchPrefix {
    /// The prefix the person's own branches get, `github_user` answering for their GitHub user;
    /// none when it's empty.
    pub fn own<'a>(&'a self, github_user: Option<&'a str>) -> Option<&'a str> {
        match self {
            settings::BranchPrefix::GitHubUser => github_user,
            settings::BranchPrefix::Custom(prefix) => Some(prefix.trim()),
            settings::BranchPrefix::None => None,
        }
        .filter(|prefix| !prefix.is_empty())
    }
}

impl Shell {
    /// Opens New Worktree for the project with key `project`, its base read on a host that holds
    /// it: this machine when it does, else the first host that does (`docs/hosts.md` 6.4).
    fn new_worktree_in(&mut self, project: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = &self.shared.read(cx).workspace;
        let Some(at) = workspace.project_index(project) else {
            return;
        };
        let part = workspace.projects[at].first_part().seat.clone();
        new_worktree::open(cx.weak_entity(), (project.clone(), part), window, cx);
    }

    /// Asks for a folder on this machine and adds the repository it is in, by its main checkout.
    pub fn add_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = pick_folder("Add Project", cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(folder) = picked.await else {
                return;
            };
            let Ok(adding) = this.update(cx, |this, cx| {
                (this.shared).update(cx, |shared, cx| shared.add_project_at(folder, true, cx))
            }) else {
                return;
            };
            if let Err(error) = adding.await {
                this.update_in(cx, |_, window, cx| {
                    modal::alert("Couldn't add the project", error, window, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Shows the worktree `made` just created in the project whose main checkout on its host is
    /// `project`, selected in this window, with a chat open on it once it runs: at once in a
    /// folder, as its container runs in Cloud (`docs/cloud.md` 6.1).
    pub fn show_new_worktree(
        &mut self,
        project: &Seat,
        made: &WorktreeId,
        read: WorktreeRead,
        cx: &mut Context<Self>,
    ) {
        let by = self.win;
        self.shared.update(cx, |shared, cx| {
            shared.show_worktrees_on(project, read, cx);
            if shared.workspace.select_worktree(by, made) {
                shared.once_running(made.clone(), Opening::NewChat(by), cx);
                cx.notify();
            }
        });
    }

    /// Takes the project out of the sidebar, and off every host that holds it, as the person
    /// asks, once they may leave its pages; `over` hears why when a host couldn't.
    fn ask_to_remove_project(
        &mut self,
        project: Key,
        over: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let pages = (self.shared.read(cx)).pages_of_projects(std::slice::from_ref(&project), cx);
        let remove = move |this: &mut Self, cx: &mut Context<Self>| {
            let removing = this.shared.update(cx, |shared, cx| shared.remove_project(&project, cx));
            cx.spawn(async move |_, cx| {
                let Err(error) = removing.await else {
                    return;
                };
                over.update(cx, |_, window, cx| {
                    modal::alert("Couldn't remove the project", error, window, cx);
                })
                .ok();
            })
            .detach();
        };
        self.ask_pages_then(pages, remove, cx);
    }

    /// Asks the person about deleting the worktree `at`, on its host, once they may leave its
    /// pages, which go with it.
    fn ask_to_delete_worktree(&mut self, at: WorktreeId, window: &Window, cx: &mut Context<Self>) {
        let workspace = &self.shared.read(cx).workspace;
        let Some(unit) = workspace.unit_of(&at) else {
            return;
        };
        let (project, branch) = unit;
        let held = &workspace.projects[project];
        let seat = held.branches[branch].seat();
        let Some(part) = held.part(&seat.host).map(|part| part.seat.clone()) else {
            return;
        };
        let here = |spot| matches!(spot, Spot::Checkout(project, branch, _) if (project, branch) == unit);
        let pages = self.shared.read(cx).pages_of(here, cx);
        let over = window.window_handle();
        let ask = move |_: &mut Self, cx: &mut Context<Self>| {
            delete_worktree::open(cx.weak_entity(), part, (at, seat.path), over, cx);
        };
        self.ask_pages_then(pages, ask, cx);
    }
}

impl Shared {
    /// Takes what `host` now reports as the worktrees of the project at `project`, in the order
    /// the person put them in, and forgets the order and folding of those it no longer lists.
    fn set_worktrees(
        &mut self,
        (project, host): (usize, HostId),
        worktrees: Vec<Listed>,
        cx: &mut Context<Self>,
    ) {
        let key = &self.workspace.projects[project].key;
        let order = settings::get(cx).worktree_order(key);
        self.workspace.set_worktrees((project, host), worktrees, order);
        let project = &self.workspace.projects[project];
        let listed = project.worktree_ids();
        if settings::get(cx).keeps_gone_worktrees(&project.key, &listed) {
            let key = project.key.clone();
            settings::update(cx, |settings| settings.keep_worktrees(&key, &listed));
        }
    }

    /// The prefix the person's own branches carry on `host` in the project at `project`, which
    /// `BranchUnit::title` leaves off: the one new worktrees' branches get (Settings → General).
    pub(crate) fn own_prefix<'a>(
        &'a self,
        (project, host): (usize, &HostId),
        cx: &'a App,
    ) -> Option<&'a str> {
        let user = self.workspace.projects.get(project)?.user(host);
        settings::get(cx).branch_prefix.own(user)
    }

    /// Moves the project at `from` among `group`, places in the sidebar's order, to `to`'s, and
    /// saves the order: what a project dragged in the sidebar does.
    pub(crate) fn move_project_among(
        &mut self,
        group: &[usize],
        from: usize,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.move_project_among(group, from, to) {
            self.save_projects(cx);
            cx.notify();
        }
    }

    /// Moves the worktree of the project at `project` from `from` to where the one at `to` is,
    /// in the sidebar's list, and keeps the order for the next launch (`docs/sidebar.md` 5, 9).
    pub fn move_worktree(
        &mut self,
        project: usize,
        from: usize,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        if !self.workspace.move_worktree(project, from, to) {
            return;
        }
        let project = &self.workspace.projects[project];
        let (key, order) = (project.key.clone(), project.worktree_ids());
        settings::update(cx, |settings| settings.set_worktree_order(&key, order));
        cx.notify();
    }

    /// Adds the repository the folder `folder` on this machine is in, by its main checkout, to
    /// this machine's projects through its workspace service, and the main window selects it when
    /// `select`; its worktrees are followed from then on. Done with the project's key, or with why it couldn't
    /// be added, as the service said.
    pub fn add_project_at(
        &mut self,
        folder: PathBuf,
        select: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<Key, String>> {
        let host = HostId::This;
        let Some(session) = Hosts::global(cx).get(&host).and_then(Host::workspace).cloned() else {
            return Task::ready(Err(workspace_service::unreached()));
        };
        let number = WorktreeRead::number();
        let adding = blocking::spawn(cx.background_executor(), move |_| {
            let client = session.client()?;
            let added = client.add_project(&folder)?;
            let projects = client.projects()?;
            let listing = session.follow_worktrees(&added.project.path);
            Ok::<_, ClientError>((added.project, projects, listing))
        });
        cx.spawn(async move |this, cx| {
            let (added, projects, listing) = adding.await.map_err(|error| error.to_string())?;
            let seat = Seat { host, path: added.path };
            this.update(cx, |this, cx| {
                this.take_projects(host, projects, cx);
                if select {
                    this.workspace.select_project(this.workspace.project_index(&added.key));
                }
                this.show_worktrees_on(&seat, WorktreeRead::of(number, listing), cx);
            })
            .map_err(|error| format!("The window closed: {error}"))?;
            Ok(added.key)
        })
    }

    /// The pages of the space with id `space`: its projects', and its loose ones.
    pub(crate) fn pages_of_space(&self, space: u64, cx: &App) -> Vec<WeakEntity<BrowserView>> {
        let settings = settings::get(cx);
        let Some(space) = settings.space_index(space).map(|at| &settings.spaces[at]) else {
            return Vec::new();
        };
        let mut pages = self.pages_of_projects(&space.projects, cx);
        pages.extend(self.pages_of(|spot| matches!(spot, Spot::Loose(of, _) if of == space.id), cx));
        pages
    }

    /// The pages of the checkouts of the projects `of`.
    pub(crate) fn pages_of_projects(&self, of: &[Key], cx: &App) -> Vec<WeakEntity<BrowserView>> {
        let at: Vec<usize> = of.iter().filter_map(|key| self.workspace.project_index(key)).collect();
        self.pages_of(|spot| matches!(spot, Spot::Checkout(project, ..) if at.contains(&project)), cx)
    }

    /// Takes the project with key `key` off every host that holds it, through each host's
    /// workspace service, then out of the window. Its files and worktrees stay as they are. Done
    /// once each host listed its projects without it, or with why one couldn't.
    pub fn remove_project(&mut self, key: &Key, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let held = self.workspace.project_index(key).map(|at| &self.workspace.projects[at]);
        let parts: Vec<Seat> = held
            .map(|project| project.parts().map(|part| part.seat.clone()).collect())
            .unwrap_or_default();
        let hosts = Hosts::global(cx);
        let mut removing = Vec::new();
        for seat in parts {
            let Some(session) = hosts.get(&seat.host).and_then(Host::workspace).cloned() else {
                return Task::ready(Err(workspace_service::unreached()));
            };
            let host = seat.host;
            let removed = blocking::spawn(cx.background_executor(), move |_| {
                let client = session.client()?;
                client.remove_project(&seat.path)?;
                client.projects()
            });
            removing.push((host, removed));
        }
        cx.spawn(async move |this, cx| {
            let mut failed = None;
            for (host, removed) in removing {
                match removed.await {
                    Ok(projects) => this
                        .update(cx, |this, cx| this.take_projects(host, projects, cx))
                        .map_err(|error| format!("The window closed: {error}"))?,
                    Err(error) => failed = failed.or(Some(error.to_string())),
                }
            }
            failed.map_or(Ok(()), Err)
        })
    }

    /// Saves the window's projects into the spaces: a new one joins the space shown, one the
    /// window no longer holds leaves its space, and each space's are in the order the window
    /// lists them, which the sidebar shows them in next time.
    pub(crate) fn save_projects(&mut self, cx: &mut Context<Self>) {
        let listed = self.workspace_projects();
        self.tell_projects(cx);
        settings::update(cx, |settings| {
            settings.reconcile_spaces(&listed);
            settings.order_spaces(&listed);
        });
    }
}
