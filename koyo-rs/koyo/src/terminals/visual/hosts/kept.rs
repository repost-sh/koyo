//! One project on two hosts, and the window kept: this Mac's clone of the repository added
//! through its own workspace service, the second's on the second host, the window showing them
//! as one project holding both hosts' checkouts (`docs/hosts.md` 3.1); then the app quit and
//! opened again on the same folders, the window as it was, from what it kept before any host is
//! heard, and again once every host's listing is shown (3.2, 6.1).

use std::path::Path;

use super::super::drive::wait_until;
use super::{PATIENCE, host_named, stop_workspace};
use crate::model::{PaneKind, Project};
use crate::place::{HostId, Key, Seat};
use crate::shell::KeptWindow;
use crate::visual::{Drawn, Result};

/// The key the workspace service gives a repository whose `origin` is either of the check's.
const REMOTE: &str = "github.com/koyo-check/hosts";

/// The data folder `data` without what an earlier run kept of the window and of this Mac's
/// projects, so the window opens as it does the first time: its workspace service stopped and its
/// folder emptied, and the kept window gone.
pub(super) fn afresh(data: &Path, said: &mut Vec<String>) -> Result<()> {
    stop_workspace(data, said);
    let service = koyo_host::daemons::Daemon::workspace(data).map_err(|error| error.to_string())?;
    let _ = std::fs::remove_dir_all(service.dir().root());
    if let Some(window) = KeptWindow::path() {
        let _ = std::fs::remove_file(window);
    }
    Ok(())
}

/// `root`, a repository on this Mac, added through its workspace service as the folder picked
/// for New Project is, and its main checkout selected once listed.
pub(super) fn add_here(drawn: &mut Drawn, root: &Path, said: &mut Vec<String>) -> Result<()> {
    let shell = drawn.shell.clone();
    let adding = drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            (shell.shared).update(cx, |shared, cx| shared.add_project_at(root.to_owned(), true, cx))
        })
    });
    let mut added = None;
    drawn.finish(PATIENCE, async { added = Some(adding.await) })?;
    let key = added.ok_or("this Mac's project wasn't added")??;
    let seat = Seat::here(root);
    wait_until(drawn, "this Mac's checkouts listed", |drawn| Ok(drawn.select(&seat, root)))?;
    said.push(format!("a project added on this Mac through its workspace service, known by {key:?}"));
    Ok(())
}

/// The window shows one project for the repository both hosts hold, at `here` on this Mac and
/// at `there` on the second host: known by the key the remote gives it, with each host's main
/// checkout. A picture of it.
pub(super) fn one_project(
    drawn: &mut Drawn,
    (here, there): (&Seat, &Seat),
    said: &mut Vec<String>,
) -> Result<()> {
    let shell = drawn.shell.clone();
    let wanted = Key::Remote { remote: REMOTE.to_owned() };
    let held = drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let at = workspace.project_index(&wanted)?;
        let project = &workspace.projects[at];
        let main_on = |seat: &Seat| (project.branches.iter()).any(|unit| unit.is_main() && unit.is_at(seat));
        let both = workspace.project_at(here) == Some(at) && workspace.project_at(there) == Some(at);
        Some((workspace.projects.len(), both && main_on(here) && main_on(there)))
    });
    match held {
        Some((1, true)) => {}
        other => {
            let words = window_words(drawn);
            return Err(format!("not one project with both hosts' checkouts ({other:?}): {words:?}"));
        }
    }
    said.push(format!("{}", drawn.save("one-project.png")?.display()));
    let name = drawn.cx.read(|cx| host_named(there.host, cx));
    said.push(format!("one project, {REMOTE}, holds this Mac's checkout and {name}'s"));
    said.extend(window_words(drawn));
    Ok(())
}

/// The app quit and opened again on the same folders: the window as it was at the quit, as it
/// kept it, before any host is heard, then once every host that holds a project, `second`
/// among them, has listed it. Pictures of both.
pub(super) fn as_it_was(drawn: &mut Drawn, second: HostId, said: &mut Vec<String>) -> Result<()> {
    let before = window_words(drawn);
    drawn.quit_and_launch()?;
    let kept = window_words(drawn);
    said.push("the app quit, and opened again on the same data and config folders".into());
    if kept != before {
        return Err(format!("the window came back as {kept:?}, not as it was: {before:?}"));
    }
    said.push(format!("{}", drawn.save("reopened.png")?.display()));
    said.push("as it opened, before any host was heard, the window as it was:".into());
    said.extend(kept);
    said.push("its rows, as they read then:".into());
    said.extend(super::rows::rows(drawn));
    let shell = drawn.shell.clone();
    let listed = |drawn: &mut Drawn| {
        drawn.cx.read(|cx| {
            let workspace = &shell.read(cx).shared.read(cx).workspace;
            let held = (workspace.projects.iter()).flat_map(Project::parts);
            let mut held = held.peekable();
            held.peek().is_some() && held.all(|part| part.read > 0)
        })
    };
    wait_until(drawn, "every host's listing shown", |drawn| Ok(listed(drawn)))?;
    let name = drawn.cx.read(|cx| host_named(second, cx));
    let mut now = Vec::new();
    let same = drawn.until(PATIENCE, |drawn| {
        now = window_words(drawn);
        Ok(now == before)
    });
    same.map_err(|error| format!("with every host heard, the window is {now:?}, not {before:?}: {error}"))?;
    said.push(format!("{}", drawn.save("reopened-heard.png")?.display()));
    said.push(format!("with this Mac and {name} heard, the window still as it was"));
    Ok(())
}

/// The window as the sidebar and the tabs show it: each project by its name and key, the one
/// selected marked, and under it each worktree by its id, on its host, in its folder, with the
/// kinds of its tabs' panes, the one selected marked. A launcher isn't among them: the window
/// keeps none, and a checkout shown with no tab has one again (`Shell::launcher_on_empty_branch`).
fn window_words(drawn: &Drawn) -> Vec<String> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let workspace = &shell.shared.read(cx).workspace;
        let mut words = Vec::new();
        for (at, project) in workspace.projects.iter().enumerate() {
            let chosen = if workspace.active_project(shell.win) == Some(at) { " (selected)" } else { "" };
            words.push(format!("{} {:?}{chosen}", project.name, project.key));
            let selected = project.branch(shell.win).map(|unit| unit.id.clone());
            for unit in &project.branches {
                let tabs: Vec<String> = (unit.tabs().iter())
                    .filter_map(|tab| {
                        let kinds: Vec<String> = (tab.panes().iter())
                            .filter(|pane| pane.kind() != PaneKind::Launcher)
                            .map(|pane| format!("{:?}", pane.kind()))
                            .collect();
                        (!kinds.is_empty()).then(|| kinds.join(" + "))
                    })
                    .collect();
                let chosen = if selected.as_ref() == Some(&unit.id) { " (selected)" } else { "" };
                let path = unit.worktree.path.display();
                let host = unit.host;
                words.push(format!("  {}{chosen} on {host:?} at {path}: [{}]", unit.id, tabs.join(", ")));
            }
        }
        words
    })
}
