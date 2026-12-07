//! Where the lane check's steps work, as the window shows it: the other host, known by the name
//! the plan gives, the plan's project on it once listed, and the sidebar's words. And what any
//! check does in the window as a click does: a checkout selected, a pane's tab shown.

use std::path::{Path, PathBuf};

use super::Lane;
use crate::hosts::Hosts;
use crate::model::{Pane, Tab};
use crate::place::{HostId, WorktreeId};
use crate::visual::{Drawn, Result};

impl Lane {
    /// The other host, once the window knows it by the name the plan gives it.
    pub fn member(&mut self) -> Result<HostId> {
        let name = self.plan.host.clone();
        let found = |cx: &gpui_kit::App| {
            (Hosts::global(cx).all())
                .find(|host| !host.id().is_this() && host.name() == name)
                .map(crate::hosts::Host::id)
        };
        self.until(&format!("the pool to list {name}"), |drawn| {
            Ok(drawn.cx.read(found).is_some())
        })?;
        (self.drawn.cx.read(found)).ok_or_else(|| format!("{name} isn't a host the window knows"))
    }

    /// The plan's project, as `host` keeps it: its main checkout.
    pub fn project_id(&self, host: HostId) -> WorktreeId {
        WorktreeId {
            host,
            path: PathBuf::from(&self.plan.project),
        }
    }

    /// The plan's project on `host`, once the window lists it.
    pub fn project_on(&mut self, host: HostId) -> Result<WorktreeId> {
        let id = self.project_id(host);
        let shell = self.drawn.shell.clone();
        let wanted = id.clone();
        self.until(&format!("{} listed", self.plan.project), |drawn| {
            Ok(drawn.cx.read(|cx| shell.read(cx).workspace.project_index(&wanted).is_some()))
        })?;
        Ok(id)
    }

    /// The other host and the plan's project on it, its main checkout selected.
    pub fn on_project(&mut self) -> Result<(HostId, WorktreeId)> {
        let member = self.member()?;
        let project = self.project_on(member)?;
        self.select_main(&project)?;
        Ok((member, project))
    }

    /// Selects the main checkout of the project whose main checkout is `id`, as a click on its
    /// row does, once the host listed its checkouts.
    pub fn select_main(&mut self, id: &WorktreeId) -> Result<()> {
        self.until("the project's checkouts listed", |drawn| Ok(drawn.select(id, &id.path)))?;
        self.drawn.draw()
    }

    /// The title of the first pane of the tab shown that is `found`: empty when none is.
    pub fn pane_title(&self, found: impl Fn(&Pane) -> bool) -> String {
        let shell = self.drawn.shell.clone();
        let title = self.drawn.cx.read(|cx| {
            let tab = shell.read(cx).workspace.tab_shown()?;
            let pane = (tab.panes().into_iter()).find(|pane| found(pane))?;
            Some(pane.title.to_string())
        });
        title.unwrap_or_default()
    }

    /// The sidebar's words: each section's heading, and under it its projects and each one's
    /// checkouts, or the row that adds one.
    pub fn sidebar_words(&self) -> Vec<String> {
        let shell = self.drawn.shell.clone();
        self.drawn.cx.read(|cx| {
            let shell = shell.read(cx);
            let mut words = Vec::new();
            for section in shell.host_sections(cx) {
                match &section.heading {
                    Some((name, Some(state))) => words.push(format!("{name}  {state}")),
                    Some((name, None)) => words.push(name.clone()),
                    None => words.push("(no heading)".to_owned()),
                }
                if section.projects.is_empty() {
                    words.push(format!("  {}", section.adding.label()));
                }
                for &at in &section.projects {
                    let project = &shell.workspace.projects[at];
                    words.push(format!("  {}", project.name));
                    for unit in &project.branches {
                        let main = if unit.is_main() { "  checkout" } else { "" };
                        let path = unit.worktree.path.display();
                        words.push(format!("    {}{main}  ({path})", unit.title(None)));
                    }
                }
            }
            words
        })
    }
}

impl Drawn {
    /// Selects the checkout at `path` of the project whose main checkout is `project`, as a
    /// click on its row does: whether the project lists it.
    pub fn select(&mut self, project: &WorktreeId, path: &Path) -> bool {
        let shell = self.shell.clone();
        self.cx.update(|cx| {
            shell.update(cx, |shell, cx| {
                let Some(at) = shell.workspace.project_index(project) else {
                    return false;
                };
                let selected = shell.workspace.select_worktree(at, path);
                cx.notify();
                selected
            })
        })
    }

    /// What `pick` takes of each pane of the checkout `at`, where it takes something.
    pub fn panes_in(&self, at: &WorktreeId, pick: impl Fn(&Pane) -> Option<u64>) -> Vec<u64> {
        let shell = self.shell.clone();
        self.cx.read(|cx| {
            (shell.read(cx).workspace.projects.iter())
                .flat_map(|project| &project.branches)
                .filter(|unit| unit.id() == *at)
                .flat_map(|unit| unit.tabs().iter().flat_map(Tab::panes))
                .filter_map(pick)
                .collect()
        })
    }

    /// Shows the tab of the first pane that is `found`, as a click on its tab does: whether a
    /// pane is.
    pub fn show_pane(&mut self, found: impl Fn(&Pane) -> bool) -> bool {
        let shell = self.shell.clone();
        self.cx.update(|cx| {
            shell.update(cx, |shell, cx| {
                let Some(((project, branch, tab), _)) = shell.workspace.find_pane(found) else {
                    return false;
                };
                shell.pick_tab(project, branch, tab, cx);
                true
            })
        })
    }

    /// How `host`'s section is headed: its name, and how it stands beside it.
    pub fn heading_of(&self, host: HostId) -> Option<(String, Option<String>)> {
        let shell = self.shell.clone();
        self.cx.read(|cx| {
            let sections = shell.read(cx).host_sections(cx);
            (sections.into_iter()).find(|section| section.host == host)?.heading
        })
    }
}
