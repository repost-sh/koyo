//! Keeps the workspace in step with git: reads each project's worktrees off the main thread,
//! adds and removes projects, and saves the list. Git is asked again on launch, whenever the
//! window comes back to the front, and after the app changes a project's worktrees itself.

use std::path::{Path, PathBuf};

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{
    Action, App, AppContext as _, ClipboardItem, Context, Div, InteractiveElement as _,
    PathPromptOptions, Task, WeakEntity, Window, actions,
};
use koyo_git::Repo;

use crate::browser::BrowserView;
use crate::model::{NewPane, Spot, Win};
use crate::settings;
use crate::shell::{Shared, Shell};
use crate::{delete_worktree, modal, new_worktree};

mod listing;

pub(crate) use listing::user_prefix;
pub use listing::{WorktreeRead, read_worktrees};

actions!(projects, [AddProject, NewWorktree]);

/// Starts a worktree of the project whose main checkout is at the path.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct NewWorktreeIn(pub PathBuf);

/// Takes the project whose main checkout is at the path out of the sidebar.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct RemoveProject(pub PathBuf);

/// Asks to stop every terminal of the checkout at the path.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct StopTerminals(pub PathBuf);

/// Asks to delete the worktree at the path.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct DeleteWorktree(pub PathBuf);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct RevealInFinder(pub PathBuf);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct CopyPath(pub PathBuf);

/// Moves the project whose main checkout is at the path to the space with the id given, and
/// shows that space.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct MoveProject(pub PathBuf, pub u64);

/// Makes a space and moves the project whose main checkout is at the path into it, shown.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = projects, no_json)]
pub struct MoveProjectToNewSpace(pub PathBuf);

/// The menu a project's row opens, for its main checkout at `path`: Move to Space first, then
/// what any project's menu offers.
pub fn project_menu(path: &Path, cx: &App) -> NativeMenu {
    let menu = NativeMenu::new()
        .submenu("Move to Space", move_to_space(path, cx))
        .separator();
    project_items(menu, path, cx)
}

/// Where the project at `path` can move (`docs/layout.md`, Moving a project to another space):
/// the spaces, the one it's in checked, then a new space.
pub fn move_to_space(path: &Path, cx: &App) -> NativeMenu {
    let settings = settings::get(cx);
    let owned = || path.to_owned();
    (settings.spaces.iter())
        .fold(NativeMenu::new(), |menu, space| {
            menu.menu_with_check(
                space.name.clone(),
                space.holds(path),
                Box::new(MoveProject(owned(), space.id)),
            )
        })
        .separator()
        .menu("New Space…", Box::new(MoveProjectToNewSpace(owned())))
}

/// What any project's menu offers, after `menu`'s own items: the profile its pages use, a new
/// worktree, the folder's items, and removing it.
pub fn project_items(menu: NativeMenu, path: &Path, cx: &App) -> NativeMenu {
    let menu = menu
        .submenu("Set Profile", crate::browser::profiles::menu(path, cx))
        .menu("New Worktree…", Box::new(NewWorktreeIn(path.to_owned())))
        .separator();
    path_items(menu, path)
        .separator()
        .menu("Remove Project", Box::new(RemoveProject(path.to_owned())))
}

/// The menu a checkout's row opens. Git can't delete a main checkout.
pub fn worktree_menu(path: &Path, is_main: bool, terminals: bool) -> NativeMenu {
    let mut menu = path_items(NativeMenu::new(), path);
    if terminals {
        menu = (menu.separator()).menu("Stop Terminals…", Box::new(StopTerminals(path.to_owned())));
    }
    if is_main {
        return menu;
    }
    menu.separator().menu(
        "Delete Worktree…",
        Box::new(DeleteWorktree(path.to_owned())),
    )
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
            if let Some(project) = this.shared.read(cx).workspace.project(this.win) {
                new_worktree::open(cx.weak_entity(), project.path.clone(), window, cx);
            }
        }))
        .on_action(
            cx.listener(|_, NewWorktreeIn(project): &NewWorktreeIn, window, cx| {
                new_worktree::open(cx.weak_entity(), project.clone(), window, cx);
            }),
        )
        .on_action(
            cx.listener(|this, DeleteWorktree(path): &DeleteWorktree, window, cx| {
                if let Some(project) = this.shared.read(cx).workspace.project_of(path) {
                    let project = project.path.clone();
                    this.ask_to_delete_worktree(project, path.clone(), window, cx);
                }
            }),
        )
        .on_action(
            cx.listener(|this, StopTerminals(path): &StopTerminals, window, cx| {
                this.stop_terminals_of(path, window, cx);
            }),
        )
        .on_action(
            cx.listener(|this, RemoveProject(path): &RemoveProject, _, cx| {
                this.ask_to_remove_project(path.clone(), cx);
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
    /// Asks for a folder and adds the repository it is in, by its main checkout.
    pub fn add_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = pick_folder("Add Project", cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(folder) = picked.await else {
                return;
            };
            let Ok(adding) = this.update(cx, |this, cx| {
                this.shared.update(cx, |shared, cx| {
                    shared.add_project_at(this.win, folder, true, cx)
                })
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

    /// Shows the worktree just created at `path` in the project at `project`, with a chat open
    /// on it.
    pub fn show_new_worktree(
        &mut self,
        project: &Path,
        path: &Path,
        read: WorktreeRead,
        cx: &mut Context<Self>,
    ) {
        let by = self.win;
        let selected = self.shared.update(cx, |shared, cx| {
            shared.show_worktrees(project, read, cx);
            let Some(project) = shared.workspace.project_index(project) else {
                return false;
            };
            let selected = shared.workspace.select_worktree(by, project, path);
            if selected {
                cx.notify();
            }
            selected
        });
        if selected {
            self.new_tab(NewPane::Chat, cx);
        }
    }

    /// Takes the project out of the sidebar, as the person asks, once they may leave its pages.
    fn ask_to_remove_project(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let pages = (self.shared.read(cx)).pages_of_projects(std::slice::from_ref(&path), cx);
        self.ask_pages_then(
            pages,
            move |shell, cx| {
                (shell.shared).update(cx, |shared, cx| shared.remove_project(&path, cx));
            },
            cx,
        );
    }

    /// Asks the person about deleting the worktree at `path` of `project`, once they may leave its
    /// pages, which go with it.
    fn ask_to_delete_worktree(
        &mut self,
        project: PathBuf,
        path: PathBuf,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let unit = self.shared.read(cx).workspace.unit_at(&path);
        let here = |spot| matches!(spot, Spot::Checkout(project, branch, _) if unit == Some((project, branch)));
        let pages = self.shared.read(cx).pages_of(here, cx);
        let over = window.window_handle();
        let ask = move |_: &mut Self, cx: &mut Context<Self>| {
            delete_worktree::open(cx.weak_entity(), project, path, over, cx);
        };
        self.ask_pages_then(pages, ask, cx);
    }
}

impl Shared {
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
        let (path, order) = (project.path.clone(), project.worktree_paths());
        settings::update(cx, |settings| settings.set_worktree_order(&path, order));
        cx.notify();
    }

    /// Adds the repository `folder` is in, by its main checkout, once git has listed its
    /// worktrees off the main thread, and selects it when `select`. Done with the main
    /// checkout's path, or with why it couldn't be added.
    pub fn add_project_at(
        &mut self,
        by: Win,
        folder: PathBuf,
        select: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<PathBuf, String>> {
        cx.spawn(async move |this, cx| {
            let (path, worktrees) = cx
                .background_spawn(async move {
                    let repo = Repo::open(&folder)?;
                    let worktrees = repo.worktrees()?;
                    Ok::<_, koyo_git::GitError>((repo.path().to_owned(), worktrees))
                })
                .await
                .map_err(|error| error.message)?;
            this.update(cx, |this, cx| {
                let selected = this.workspace.active_project(by);
                let project = this.workspace.add_project(path.clone());
                if !select {
                    this.workspace.select_project(selected);
                }
                this.set_worktrees(project, worktrees, cx);
                this.save_projects(cx);
                cx.notify();
            })
            .map_err(|error| format!("The window closed: {error}"))?;
            Ok(path)
        })
    }

    /// The pages of the space with id `space`: its projects', and its loose ones.
    pub(crate) fn pages_of_space(&self, space: u64, cx: &App) -> Vec<WeakEntity<BrowserView>> {
        let settings = settings::get(cx);
        let Some(space) = settings.space_index(space).map(|at| &settings.spaces[at]) else {
            return Vec::new();
        };
        let mut pages = self.pages_of_projects(&space.projects, cx);
        pages.extend(self.pages_of(|spot| spot == Spot::Loose(space.id), cx));
        pages
    }

    /// The pages of the checkouts of the projects `of`.
    pub(crate) fn pages_of_projects(&self, of: &[PathBuf], cx: &App) -> Vec<WeakEntity<BrowserView>> {
        let at: Vec<usize> = of.iter().filter_map(|path| self.workspace.project_index(path)).collect();
        self.pages_of(|spot| matches!(spot, Spot::Checkout(project, ..) if at.contains(&project)), cx)
    }

    /// Takes the project out of the sidebar. Its files and worktrees stay as they are.
    pub fn remove_project(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(project) = self.workspace.project_index(path) {
            self.workspace.remove_project(project);
            self.save_projects(cx);
            cx.notify();
        }
    }

    /// Saves the projects, a new one joining the space shown and one gone leaving its space.
    pub(crate) fn save_projects(&mut self, cx: &mut Context<Self>) {
        let paths = self.workspace.paths();
        settings::update(cx, |settings| {
            settings.projects = paths;
            settings.reconcile_spaces();
        });
    }
}
