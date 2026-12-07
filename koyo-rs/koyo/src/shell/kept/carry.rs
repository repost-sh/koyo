//! The window and the pinned pages carried over from host and path to keys and ids, once, as the
//! app launches (`crate::shell::carry_over`). The builds before kept each checkout's tabs, and the
//! one selected in each project, by the checkout's folder and its project's main checkout; the
//! window keeps each project by its key now, with its worktrees, by their ids, as this machine's
//! workspace service lists them, the tabs on those that had them. A page's project, a loose or a
//! pinned one's, is kept by its key. What names no project or worktree of this machine's goes,
//! another host's too. The builds before those kept a checkout's pages in a file of their own,
//! `browser-tabs.json`: the first time there's no window file, they come back from it, each a tab
//! of its own as they did then, and that file is left as it is for a build that still reads it.

use std::path::{Path, PathBuf};

use koyo_workspace_control::Project;
use serde::Deserialize;
use serde_json::Value;

use super::{FILE, Kept, KeptHost, KeptPane, KeptProject, KeptSpace, KeptTree, KeptWorktree};
use crate::blocking::Blocking;
use crate::kept_file;
use crate::place::HostId;
use crate::place::before::{Before, Names, Naming};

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
    #[serde(default)]
    host: Option<String>,
    project: PathBuf,
    checkout: PathBuf,
}

/// A checkout's tabs.
#[derive(Deserialize)]
struct CheckoutBefore {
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

/// The place `path` on `host` as the builds before named it.
fn place(host: Option<String>, path: PathBuf) -> Before {
    match host {
        Some(host) => Before::On { host, path },
        None => Before::Here(path),
    }
}

/// Carries the window and the pinned pages kept in the data folder `data` over, each where it's
/// kept as the builds before kept it, and writes it again.
pub fn carry(data: &Path, naming: &mut Naming<'_>, may: Blocking<'_>) {
    let window = data.join(FILE);
    let before = if window.exists() {
        window_before(&window, may)
    } else {
        pages_before(data, may)
    };
    if let Some(before) = before {
        let kept = carried(before, naming.names());
        if let Some(json) = kept_file::encode(&kept) {
            kept_file::write_atomic(&window, &json, may);
            log::info!("carried {} over to projects' keys and worktrees' ids", window.display());
        }
    }
    carry_pinned(&data.join(super::pinned::FILE), naming, may);
}

/// The window's file at `path`, if it's as the builds before wrote it: with each checkout's
/// tabs apart from its project.
fn window_before(path: &Path, may: Blocking<'_>) -> Option<WindowBefore> {
    let value = kept_file::read::<Value>(path, may)?;
    value.get("checkouts")?;
    serde_json::from_value(value)
        .inspect_err(|error| log::warn!("couldn't carry {} over: {error}", path.display()))
        .ok()
}

/// The pages the builds before kept in their own file in `data`, as the window's file kept
/// them after, if there's one: each a tab of its own, the first shown.
fn pages_before(data: &Path, may: Blocking<'_>) -> Option<WindowBefore> {
    let pages: PagesBefore = kept_file::read(&data.join(PAGES_BEFORE), may)?;
    let checkouts = (pages.checkouts.into_iter())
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
    Some(WindowBefore {
        projects: Vec::new(),
        checkouts,
        spaces: Vec::new(),
    })
}

/// The window `before` kept, as it's kept now: each project of this machine's it named, in the
/// order it named them, with every worktree `names` lists of it, the tabs on those it kept.
fn carried(before: WindowBefore, names: &Names) -> Kept {
    let mut projects: Vec<KeptProject> = Vec::new();
    let kept_projects = (before.projects.iter().map(|kept| (&kept.host, &kept.project)))
        .chain(before.checkouts.iter().map(|kept| (&kept.host, &kept.project)));
    for (host, path) in kept_projects {
        let Some((project, worktrees)) = names.project(&place(host.clone(), path.clone()))
        else {
            continue;
        };
        if projects.iter().all(|kept| kept.key != project.key) {
            projects.push(project_of(project, worktrees));
        }
    }
    for kept in before.projects {
        let selected = names.worktree(&place(kept.host, kept.checkout));
        if let Some((id, key)) = selected
            && let Some(project) = projects.iter_mut().find(|project| project.key == *key)
        {
            project.selected = Some(id.clone());
        }
    }
    for kept in before.checkouts {
        let Some((id, _)) = names.worktree(&place(kept.host, kept.checkout)) else {
            continue;
        };
        let worktrees = projects.iter_mut().flat_map(|project| &mut project.worktrees);
        if let Some(worktree) = worktrees.into_iter().find(|worktree| worktree.id == *id) {
            worktree.shown = kept.shown;
            worktree.collapsed = kept.collapsed;
            worktree.tabs = kept.tabs;
        }
    }
    Kept {
        projects,
        spaces: (before.spaces.into_iter())
            .filter_map(|space| serde_json::from_value(loose_carried(space, names)).ok())
            .collect::<Vec<KeptSpace>>(),
    }
}

/// `project`, held on this machine, with `worktrees` and no tabs yet.
fn project_of(project: &Project, worktrees: &[koyo_workspace_control::Worktree]) -> KeptProject {
    KeptProject {
        key: project.key.clone(),
        name: project.name.clone(),
        hosts: vec![KeptHost {
            host: HostId::This,
            path: project.path.clone(),
        }],
        selected: None,
        worktrees: (worktrees.iter())
            .map(|worktree| KeptWorktree {
                id: worktree.id.clone(),
                host: HostId::This,
                path: worktree.path.clone(),
                head: worktree.head.clone(),
                main: worktree.main,
                shown: 0,
                collapsed: false,
                tabs: Vec::new(),
            })
            .collect(),
    }
}

/// A space's loose pages, `space`, each page's project named by its key: none for a page of no
/// project, or of one this machine doesn't hold.
fn loose_carried(mut space: Value, names: &Names) -> Value {
    if let Some(Value::Array(tabs)) = space.get_mut("tabs") {
        for tab in tabs.iter_mut().filter_map(Value::as_object_mut) {
            let project = tab.remove("project");
            let key = project.and_then(|project| key(&project, names));
            if let Some(key) = key {
                tab.insert("project".to_owned(), key);
            }
        }
    }
    space
}

/// The key of the project whose main checkout `project` names, as the builds before named it.
fn key(project: &Value, names: &Names) -> Option<Value> {
    let before = serde_json::from_value::<Before>(project.clone()).ok()?;
    serde_json::to_value(names.key(&before)?).ok()
}

/// Carries the pinned pages' file at `path` over, if a page's project is named as the builds
/// before named it, by its main checkout, and writes it again.
fn carry_pinned(path: &Path, naming: &mut Naming<'_>, may: Blocking<'_>) {
    let Some(mut value) = kept_file::read::<Value>(path, may) else {
        return;
    };
    let named_before = |tab: &Value| tab.get("project").is_some_and(Value::is_string);
    let mut tabs = (value.get("tabs").and_then(Value::as_array)).into_iter().flatten();
    if !tabs.any(named_before) {
        return;
    }
    let names = naming.names();
    if let Some(Value::Array(tabs)) = value.get_mut("tabs") {
        for tab in tabs.iter_mut().filter_map(Value::as_object_mut) {
            let Some(project) = tab.remove("project") else {
                continue;
            };
            let project = if project.is_string() { key(&project, names) } else { Some(project) };
            if let Some(project) = project {
                tab.insert("project".to_owned(), project);
            }
        }
    }
    if let Some(json) = kept_file::encode(&value) {
        kept_file::write_atomic(path, &json, may);
        log::info!("carried {} over to projects' keys", path.display());
    }
}
