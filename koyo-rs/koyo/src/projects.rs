//! The projects and their worktrees in the window, as their host's workspace service lists them
//! (`listing`): added and taken out through it, each project's worktrees followed, and the
//! window's order of them kept in their spaces. The menus and actions of a project's and a
//! checkout's rows.

use std::path::{Path, PathBuf};

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{
    Action, AnyWindowHandle, App, ClipboardItem, Context, Div, InteractiveElement as _,
    PathPromptOptions, Task, WeakEntity, Window, actions,
};
use koyo_git::Worktree;
use koyo_workspace_control::{ClientError, Project};

use crate::browser::BrowserView;
use crate::model::{PaneKind, Spot};
use crate::blocking;
use crate::hosts::{Host, Hosts};
use crate::place::{HostId, WorktreeId};
use crate::settings;
use crate::shell::{Shell, add_project};
use crate::workspace_service;
use crate::{delete_worktree, modal, new_worktree};

mod listing;
#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "visual-check"))]
pub use listing::read_worktrees;
pub use listing::WorktreeRead;

actions!(projects, [NewWorktree]);

/// Adds a project on the host given: on this machine a folder picked, on a member a path typed
/// for it (`shell::add_project`).
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct AddProject(pub HostId);

/// Starts a worktree of the project whose main checkout this is, on its host.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct NewWorktreeIn(pub WorktreeId);

/// Takes the project whose main checkout this is out of the sidebar.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct RemoveProject(pub WorktreeId);

/// Asks to stop every terminal of the checkout, on its host.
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

/// Moves the project whose main checkout this is to the space with the id given, and shows
/// that space.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct MoveProject(pub WorktreeId, pub u64);

/// Makes a space and moves the project whose main checkout this is into it, shown.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct MoveProjectToNewSpace(pub WorktreeId);

/// The menu a project's row opens, for its main checkout `project`: Move to Space first, then
/// what any project's menu offers.
pub fn project_menu(project: &WorktreeId, cx: &App) -> NativeMenu {
    let menu = NativeMenu::new()
        .submenu("Move to Space", move_to_space(project, cx))
        .separator();
    project_items(menu, project, cx)
}

/// Where `project` can move (`docs/layout.md`, Moving a project to another space): the spaces,
/// the one it's in checked, then a new space.
pub fn move_to_space(project: &WorktreeId, cx: &App) -> NativeMenu {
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
        .menu("New Space…", Box::new(MoveProjectToNewSpace(owned())))
}

/// What any project's menu offers, after `menu`'s own items: the profile its pages use; a new
/// worktree, which its host's service makes; on this machine the folder's items, which need its
/// files; and removing it.
pub fn project_items(menu: NativeMenu, project: &WorktreeId, cx: &App) -> NativeMenu {
    let mut menu = menu.submenu("Set Profile", crate::browser::profiles::menu(&project.path, cx));
    menu = menu.menu("New Worktree…", Box::new(NewWorktreeIn(project.clone())));
    if let Some(path) = project.local() {
        menu = path_items(menu.separator(), path);
    }
    (menu.separator()).menu("Remove Project", Box::new(RemoveProject(project.clone())))
}

/// The menu the row of checkout `at` opens: the folder's items on this machine, which need its
/// files, and what its host does. Git can't delete a main checkout.
pub fn worktree_menu(at: &WorktreeId, is_main: bool, terminals: bool) -> NativeMenu {
    let mut menu = match at.local() {
        Some(path) => path_items(NativeMenu::new(), path).separator(),
        None => NativeMenu::new(),
    };
    if terminals {
        menu = (menu.menu("Stop Terminals…", Box::new(StopTerminals(at.clone())))).separator();
    }
    if is_main {
        return menu;
    }
    menu.menu("Delete Worktree…", Box::new(DeleteWorktree(at.clone())))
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
    root.on_action(cx.listener(|this, AddProject(host): &AddProject, window, cx| {
            this.add_project(*host, window, cx);
        }))
        .on_action(cx.listener(|this, _: &NewWorktree, window, cx| {
            if let Some(project) = this.workspace.project().map(|project| project.id.clone()) {
                new_worktree::open(cx.weak_entity(), project, window, cx);
            }
        }))
        .on_action(
            cx.listener(|_, NewWorktreeIn(project): &NewWorktreeIn, window, cx| {
                new_worktree::open(cx.weak_entity(), project.clone(), window, cx);
            }),
        )
        .on_action(
            cx.listener(|this, DeleteWorktree(at): &DeleteWorktree, window, cx| {
                if let Some(project) = this.workspace.project_of(at) {
                    let project = project.id.clone();
                    this.ask_to_delete_worktree(project, at.clone(), window, cx);
                }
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
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_owned)) {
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
    /// Takes what git now reports as the worktrees of the project at `project`, in the order
    /// the person put them in, and forgets the order and folding of those it no longer lists.
    fn set_worktrees(&mut self, project: usize, worktrees: Vec<Worktree>, cx: &mut Context<Self>) {
        let id = &self.workspace.projects[project].id;
        let order = settings::get(cx).worktree_order(id);
        self.workspace.set_worktrees(project, worktrees, order);
        let project = &self.workspace.projects[project];
        let listed = project.worktree_paths();
        if settings::get(cx).keeps_gone_worktrees(&project.id, &listed) {
            let id = project.id.clone();
            settings::update(cx, |settings| settings.keep_worktrees(&id, &listed));
        }
    }

    /// The prefix the person's own branches carry in the project at `project`, which
    /// `BranchUnit::title` leaves off: the one new worktrees' branches get (Settings → General).
    pub(crate) fn own_prefix<'a>(&'a self, project: usize, cx: &'a App) -> Option<&'a str> {
        let user = self.workspace.projects.get(project)?.user.as_deref();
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
        let (id, order) = (project.id.clone(), project.worktree_paths());
        settings::update(cx, |settings| settings.set_worktree_order(&id, order));
        cx.notify();
    }

    /// Adds a project on `host`: on this machine it asks for a folder and adds the repository it
    /// is in, by its main checkout; on a member, whose folders can't be picked here, it opens the
    /// dialog that takes a path typed for it (`shell::add_project`).
    pub fn add_project(&mut self, host: HostId, window: &mut Window, cx: &mut Context<Self>) {
        if !host.is_this() {
            return add_project::open(cx.weak_entity(), host, window, cx);
        }
        let picked = pick_folder("Add Project", cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(folder) = picked.await else {
                return;
            };
            let adding = this.update(cx, |this, cx| this.add_project_at(HostId::This, folder, true, cx));
            let Ok(adding) = adding
            else {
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

    /// Adds the repository `folder` is in on `host`, by its main checkout, to the host's projects
    /// through its workspace service, and selects it when `select`; its worktrees are followed
    /// from then on. A member's folder is a path on that host, as typed for it, `~` its home there
    /// as the host says (`add_project::on_host`): there's no picking a folder of another machine
    /// (`docs/remote.md` 7.2). Done with the main checkout's path, or with why it couldn't be
    /// added, as the host said.
    pub fn add_project_at(
        &mut self,
        host: HostId,
        folder: PathBuf,
        select: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<PathBuf, String>> {
        let Some(client) = Hosts::global(cx).get(&host).and_then(Host::workspace).cloned() else {
            return Task::ready(Err(workspace_service::unreached()));
        };
        let number = WorktreeRead::number();
        let adding = blocking::spawn(cx.background_executor(), move |_| {
            let folder = add_project::on_host(&folder, || client.facts().map(|facts| facts.home))?;
            let added = client.add_project(&folder)?;
            let projects = client.projects()?;
            let listing = client.follow(&added.project.path);
            Ok::<_, ClientError>((added.project.path, projects, listing))
        });
        cx.spawn(async move |this, cx| {
            let (path, projects, listing) = adding.await.map_err(|error| error.to_string())?;
            let id = WorktreeId { host, path };
            this.update(cx, |this, cx| {
                this.take_projects(host, listed_on(host, projects), cx);
                if select {
                    this.workspace.select_project(this.workspace.project_index(&id));
                }
                this.show_worktrees_on(&id, WorktreeRead::of(number, listing), cx);
            })
            .map_err(|error| format!("The window closed: {error}"))?;
            Ok(id.path)
        })
    }

    /// Shows the worktree just created at `path` in the project `project`, on its host, with a
    /// chat open on it.
    pub fn show_new_worktree(
        &mut self,
        project: &WorktreeId,
        path: &Path,
        read: WorktreeRead,
        cx: &mut Context<Self>,
    ) {
        self.show_worktrees_on(project, read, cx);
        let Some(project) = self.workspace.project_index(project) else {
            return;
        };
        if self.workspace.select_worktree(project, path) {
            self.new_tab(PaneKind::Chat, cx);
        }
    }

    /// Takes the project out of the sidebar, as the person asks, once they may leave its pages;
    /// `over` hears why when its host couldn't.
    fn ask_to_remove_project(
        &mut self,
        project: WorktreeId,
        over: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let pages = self.pages_of_projects(std::slice::from_ref(&project));
        let remove = move |shell: &mut Self, cx: &mut Context<Self>| {
            let removing = shell.remove_project(&project, cx);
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

    /// Asks the person about deleting the worktree `at` of `project`, on their host, once they
    /// may leave its pages, which go with it.
    fn ask_to_delete_worktree(
        &mut self,
        project: WorktreeId,
        at: WorktreeId,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let unit = self.workspace.unit_at(&at);
        let path = at.path;
        let here = |spot| matches!(spot, Spot::Checkout(project, branch, _) if unit == Some((project, branch)));
        let pages = self.pages_of(here);
        let over = window.window_handle();
        let ask = move |_: &mut Self, cx: &mut Context<Self>| {
            delete_worktree::open(cx.weak_entity(), project, path, over, cx);
        };
        self.ask_pages_then(pages, ask, cx);
    }

    /// The pages of the space with id `space`: its projects', and its loose ones.
    pub(crate) fn pages_of_space(&self, space: u64, cx: &App) -> Vec<WeakEntity<BrowserView>> {
        let settings = settings::get(cx);
        let Some(space) = settings.space_index(space).map(|at| &settings.spaces[at]) else {
            return Vec::new();
        };
        let mut pages = self.pages_of_projects(&space.projects);
        pages.extend(self.pages_of(|spot| spot == Spot::Loose(space.id)));
        pages
    }

    /// The pages of `projects`' checkouts.
    pub(crate) fn pages_of_projects(
        &self,
        projects: &[WorktreeId],
    ) -> Vec<WeakEntity<BrowserView>> {
        let at: Vec<usize> = projects.iter().filter_map(|id| self.workspace.project_index(id)).collect();
        self.pages_of(|spot| matches!(spot, Spot::Checkout(project, ..) if at.contains(&project)))
    }

    /// Takes the project out of its host's projects through the host's workspace service, then
    /// out of the window. Its files and worktrees stay as they are. Done once the host listed its
    /// projects without it, or with why it couldn't.
    pub fn remove_project(&mut self, id: &WorktreeId, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let host = id.host;
        let Some(client) = Hosts::global(cx).get(&host).and_then(Host::workspace).cloned() else {
            return Task::ready(Err(workspace_service::unreached()));
        };
        let path = id.path.clone();
        let removing = blocking::spawn(cx.background_executor(), move |_| {
            client.remove_project(&path)?;
            client.projects()
        });
        cx.spawn(async move |this, cx| {
            let projects = removing.await.map_err(|error| error.to_string())?;
            this.update(cx, |this, cx| this.take_projects(host, listed_on(host, projects), cx))
                .map_err(|error| format!("The window closed: {error}"))
        })
    }

    /// Saves the window's projects into the spaces: a new one joins the space shown, one its host
    /// was heard without leaves its space, and each space's are in the order the window lists
    /// them, which the sidebar shows them in next time.
    pub(crate) fn save_projects(&mut self, cx: &mut Context<Self>) {
        let listed = self.workspace_projects();
        let heard = workspace_service::heard(cx);
        settings::update(cx, |settings| {
            settings.reconcile_spaces(&listed, &heard);
            settings.order_spaces(&listed);
        });
    }
}

/// The main checkouts of `projects`, the projects on `host`.
fn listed_on(host: HostId, projects: Vec<Project>) -> Vec<WorktreeId> {
    (projects.into_iter())
        .map(|project| WorktreeId {
            host,
            path: project.path,
        })
        .collect()
}
