//! Where the lane check's steps work, as the window shows it: the other host, known by the name
//! the plan gives, the plan's project on it once listed, and the sidebar's words. And what any
//! check does in the window as a click does: a checkout selected, a pane's tab shown.

use std::path::{Path, PathBuf};

use super::Lane;
use crate::hosts::Hosts;
use crate::model::{Pane, Tab, TermRef};
use crate::place::{HostId, Seat};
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
    pub fn project_id(&self, host: HostId) -> Seat {
        Seat {
            host,
            path: PathBuf::from(&self.plan.project),
        }
    }

    /// The plan's project on `host`, once the window lists it: its main checkout there.
    pub fn project_on(&mut self, host: HostId) -> Result<Seat> {
        let id = self.project_id(host);
        let shell = self.drawn.shell.clone();
        let wanted = id.clone();
        self.until(&format!("{} listed", self.plan.project), |drawn| {
            let listed = |cx: &gpui_kit::App| {
                shell.read(cx).shared.read(cx).workspace.project_at(&wanted).is_some()
            };
            Ok(drawn.cx.read(listed))
        })?;
        Ok(id)
    }

    /// The other host and the plan's project on it, its main checkout selected.
    pub fn on_project(&mut self) -> Result<(HostId, Seat)> {
        let member = self.member()?;
        let project = self.project_on(member)?;
        self.select_main(&project)?;
        Ok((member, project))
    }

    /// Selects the main checkout of the project whose main checkout is `id`, as a click on its
    /// row does, once the host listed its checkouts.
    pub fn select_main(&mut self, id: &Seat) -> Result<()> {
        self.until("the project's checkouts listed", |drawn| Ok(drawn.select(id, &id.path)))?;
        self.drawn.draw()
    }

    /// The title of the first pane of the tab shown that is `found`: empty when none is.
    pub fn pane_title(&self, found: impl Fn(&Pane) -> bool) -> String {
        let shell = self.drawn.shell.clone();
        let title = self.drawn.cx.read(|cx| {
            let shell = shell.read(cx);
            let tab = shell.shared.read(cx).workspace.tab_shown(shell.win)?;
            let pane = (tab.panes().into_iter()).find(|pane| found(pane))?;
            Some(pane.title.to_string())
        });
        title.unwrap_or_default()
    }

    /// The sidebar's words: its projects, each with its checkouts, or the row that adds one.
    pub fn sidebar_words(&self) -> Vec<String> {
        let shell = self.drawn.shell.clone();
        self.drawn.cx.read(|cx| {
            let workspace = &shell.read(cx).shared.read(cx).workspace;
            let mut words = Vec::new();
            if workspace.projects.is_empty() {
                words.push("Add project".to_owned());
            }
            for project in &workspace.projects {
                words.push(project.name.to_string());
                for unit in &project.branches {
                    let main = if unit.is_main() { "  checkout" } else { "" };
                    let path = unit.worktree.path.display();
                    words.push(format!("  {}{main}  ({path})", unit.title(None)));
                }
            }
            words
        })
    }
}

impl Drawn {
    /// Selects the checkout at `path` of the project whose main checkout is `project`, as a
    /// click on its row does: whether the project lists it.
    pub fn select(&mut self, project: &Seat, path: &Path) -> bool {
        let shell = self.shell.clone();
        self.cx.update(|cx| {
            shell.update(cx, |shell, cx| {
                let by = shell.win;
                shell.shared.update(cx, |shared, cx| {
                    if shared.workspace.project_at(project).is_none() {
                        return false;
                    }
                    let seat = Seat {
                        host: project.host,
                        path: path.to_owned(),
                    };
                    let selected = shared.workspace.select_at(by, &seat);
                    cx.notify();
                    selected
                })
            })
        })
    }

    /// The terminals the panes of the checkout `at` hold: a terminal's own, each of its terminal
    /// group's, and the ones chats' CLIs run in.
    pub fn terminals_in(&self, at: &Seat) -> Vec<TermRef> {
        self.panes_in(at, |pane| pane.terminals().cloned().collect::<Vec<_>>())
    }

    /// What `pick` takes of each pane of the checkout `at`: nothing, one id, or several, as a
    /// terminal group's terminals.
    pub fn panes_in<T, I: IntoIterator<Item = T>>(
        &self,
        at: &Seat,
        pick: impl Fn(&Pane) -> I,
    ) -> Vec<T> {
        let shell = self.shell.clone();
        self.cx.read(|cx| {
            (shell.read(cx).shared.read(cx).workspace.projects.iter())
                .flat_map(|project| &project.branches)
                .filter(|unit| unit.is_at(at))
                .flat_map(|unit| unit.tabs().iter().flat_map(Tab::panes))
                .flat_map(pick)
                .collect()
        })
    }

    /// Shows the tab of the first pane that is `found`, as a click on its tab does: whether a
    /// pane is.
    pub fn show_pane(&mut self, found: impl Fn(&Pane) -> bool) -> bool {
        let shell = self.shell.clone();
        self.cx.update(|cx| {
            shell.update(cx, |shell, cx| {
                let Some(((project, branch, tab), _)) =
                    shell.shared.read(cx).workspace.find_pane(found)
                else {
                    return false;
                };
                shell.pick_tab(project, branch, tab, cx);
                true
            })
        })
    }

    /// Shows `terminal`, as a click on its row in its group or on its tab does: whether a pane
    /// holds it.
    pub fn show_terminal(&mut self, terminal: &TermRef) -> bool {
        let shell = self.shell.clone();
        self.cx.update(|cx| {
            shell.update(cx, |shell, cx| {
                let by = shell.win;
                let shown = shell.shared.update(cx, |shared, cx| {
                    let shown = shared.workspace.show_terminal(by, terminal);
                    cx.notify();
                    shown
                });
                if shown.is_some() {
                    shell.keys_to_shown_tab(cx);
                }
                shown.is_some()
            })
        })
    }
}
