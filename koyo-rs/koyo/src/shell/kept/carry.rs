//! The window and the pinned pages carried over from host and path to keys and ids, once, as
//! they're read at launch (`docs/hosts.md` 3.2). The builds before kept each checkout's tabs, and
//! the one selected in each project, by the checkout's folder and its project's main checkout;
//! the window keeps each project by its key now, with its worktrees, by their ids, as this
//! machine's workspace service lists them, the tabs on those that had them. A page's project, a
//! loose or a pinned one's, is kept by its key. What names no project or worktree of this
//! machine's goes, and so does what names another host's. The builds before those kept a
//! checkout's pages in a file of their own, `browser-tabs.json`: the first time there's no window
//! file, they come back from it, each a tab of its own as they did then, and that file is left as
//! it is for a build that still reads it.

use std::path::{Path, PathBuf};
use std::slice;

use koyo_workspace_control::{Project, Worktree};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::{Kept, KeptPane, KeptProject, KeptSpace, KeptTree, KeptWorktree};
use crate::blocking::Blocking;
use crate::kept_file;
use crate::place::Seat;
use crate::place::before::{self, Naming};
use crate::settings::objects_within;

#[cfg(test)]
mod tests;

/// What the pages' own file was called, beside the window's.
const PAGES_BEFORE: &str = "browser-tabs.json";

/// The window's file as the builds before wrote it.
#[derive(Deserialize)]
struct WindowBefore {
    #[serde(default)]
    projects: Vec<SelectedBefore>,
    checkouts: Vec<CheckoutBefore>,
    #[serde(default)]
    spaces: Vec<Value>,
}

/// The checkout selected in a project.
#[derive(Deserialize)]
struct SelectedBefore {
    /// The host the project was on; none for this machine.
    #[serde(default)]
    host: Option<String>,
    project: PathBuf,
    checkout: PathBuf,
}

/// A checkout's tabs.
#[derive(Deserialize)]
struct CheckoutBefore {
    /// The host the checkout was on; none for this machine.
    #[serde(default)]
    host: Option<String>,
    project: PathBuf,
    checkout: PathBuf,
    #[serde(default)]
    shown: usize,
    #[serde(default)]
    collapsed: bool,
    tabs: Vec<KeptTree>,
}

/// The pages' own file.
#[derive(Deserialize)]
struct PagesBefore {
    #[serde(default)]
    checkouts: Vec<PagesOf>,
}

#[derive(Deserialize)]
struct PagesOf {
    project: PathBuf,
    checkout: PathBuf,
    tabs: Vec<PageBefore>,
}

#[derive(Deserialize)]
struct PageBefore {
    url: String,
    #[serde(default)]
    title: String,
}

/// What the window's file at `path` holds, carried over first with what `naming` names if it's
/// kept as the builds before kept it; with no file there, the pages the builds before those kept
/// in their own file beside it, carried over and written there.
pub(super) fn read(path: &Path, naming: &Naming<'_>, may: Blocking<'_>) -> Option<Kept> {
    if path.exists() {
        return kept_file::read_carrying(path, |value| carried(value, naming), may);
    }
    let pages: PagesBefore = kept_file::read(&path.with_file_name(PAGES_BEFORE), may)?;
    let kept = kept_of(pages.window(), naming);
    let carry = |value: &mut Value| serde_json::to_value(&kept).map(|json| *value = json).is_ok();
    kept_file::carry_over(path, &mut Value::Null, carry, serde_json::to_vec, may);
    Some(kept)
}

/// Carries `value`, the window's file as it's read, over with what `naming` names, if it's kept
/// as the builds before kept it, with each checkout's tabs apart from its project: whether it was.
fn carried(value: &mut Value, naming: &Naming<'_>) -> bool {
    if value.get("checkouts").is_none() {
        return false;
    }
    let before = WindowBefore::deserialize(&*value)
        .inspect_err(|error| log::warn!("couldn't carry the window over: {error}"));
    let Ok(kept) = before.and_then(|before| serde_json::to_value(kept_of(before, naming))) else {
        return false;
    };
    *value = kept;
    true
}

/// Carries `value`, the pinned pages as they're read, over with what `naming` names, if a page's
/// project is named as the builds before named it: whether one was.
pub(super) fn pins_carried(value: &mut Value, naming: &Naming<'_>) -> bool {
    let mut carried = false;
    for page in objects_within(value, &["tabs"]) {
        carried |= project_carried(page, naming);
    }
    carried
}

impl PagesBefore {
    /// The pages as the window's file kept them after: each a tab of its own, the first shown.
    fn window(self) -> WindowBefore {
        let checkouts = (self.checkouts.into_iter())
            .map(|kept| CheckoutBefore {
                host: None,
                project: kept.project,
                checkout: kept.checkout,
                shown: 0,
                collapsed: false,
                tabs: (kept.tabs.into_iter())
                    .map(|tab| {
                        KeptTree::Pane(KeptPane::Page {
                            url: tab.url,
                            title: tab.title,
                            by_agent: false,
                            session: koyo_browser_ipc::Session::default(),
                        })
                    })
                    .collect(),
            })
            .collect();
        WindowBefore {
            projects: Vec::new(),
            checkouts,
            spaces: Vec::new(),
        }
    }
}

/// The window `before` kept, as it's kept now: each project of this machine's it named, in the
/// order it named them, with every worktree `naming` lists of it, the tabs on those it kept.
fn kept_of(mut before: WindowBefore, naming: &Naming<'_>) -> Kept {
    before.projects.retain(|kept| kept.host.is_none());
    before.checkouts.retain(|kept| kept.host.is_none());
    let mut projects: Vec<KeptProject> = Vec::new();
    let named = (before.projects.iter().map(|kept| &kept.project))
        .chain(before.checkouts.iter().map(|kept| &kept.project));
    for path in named {
        let Some(project) = naming.project(path) else {
            continue;
        };
        if projects.iter().all(|kept| kept.key != project.key) {
            projects.push(project_of(project, &naming.worktrees(path)));
        }
    }
    for kept in before.projects {
        let id = naming.id(&kept.checkout, slice::from_ref(&kept.project));
        let key = naming.key(&kept.project);
        let project = projects.iter_mut().find(|project| key == Some(&project.key));
        if let (Some(id), Some(project)) = (id, project) {
            project.selected = Some(id);
        }
    }
    for kept in before.checkouts {
        let Some(id) = naming.id(&kept.checkout, slice::from_ref(&kept.project)) else {
            continue;
        };
        let worktrees = projects.iter_mut().flat_map(|project| &mut project.worktrees);
        if let Some(worktree) = worktrees.into_iter().find(|worktree| worktree.id == id) {
            worktree.shown = kept.shown;
            worktree.collapsed = kept.collapsed;
            worktree.tabs = kept.tabs;
        }
    }
    let spaces = before.spaces.into_iter().map(|space| loose_carried(space, naming));
    Kept {
        projects,
        spaces: spaces.filter_map(|space| KeptSpace::deserialize(&space).ok()).collect(),
    }
}

/// `project`, held on this machine, with `worktrees` and no tabs yet.
fn project_of(project: &Project, worktrees: &[Worktree]) -> KeptProject {
    KeptProject {
        key: project.key.clone(),
        name: project.name.clone(),
        hosts: vec![Seat::here(&project.path)],
        selected: None,
        worktrees: (worktrees.iter())
            .map(|worktree| KeptWorktree {
                id: worktree.id.clone(),
                seat: Seat::here(&worktree.path),
                head: worktree.head.clone(),
                main: worktree.main,
                shown: 0,
                collapsed: false,
                tabs: Vec::new(),
            })
            .collect(),
    }
}

/// A space's loose pages, `space`, each page's project named by its key.
fn loose_carried(mut space: Value, naming: &Naming<'_>) -> Value {
    for page in objects_within(&mut space, &["tabs"]) {
        project_carried(page, naming);
    }
    space
}

/// `page`'s project named by its key, if it's named as the builds before named it, by its main
/// checkout: whether it was. One this machine's service doesn't list goes, another host's too.
fn project_carried(page: &mut Map<String, Value>, naming: &Naming<'_>) -> bool {
    let Some(project) = page.get("project").filter(|project| before::names_before(project)) else {
        return false;
    };
    if let Some(key) = naming.key_of(project) {
        page.insert("project".to_owned(), key);
    } else {
        page.remove("project");
    }
    true
}
