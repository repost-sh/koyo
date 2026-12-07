//! Projects added on the second host as a person adds them: the first from the Add project row of
//! its section, the dialog refusing a folder in no repository first in the host's words; the
//! second from New Project on the host, the entry the + and the File menu offer for it.

use std::path::Path;

use gpui_kit::{Entity, Pixels, Point};

use super::super::drive::{act, click, wait_until};
use super::{PATIENCE, host_named};
use crate::modal;
use crate::place::{HostId, WorktreeId};
use crate::shell::add_project::AddProjectDialog;
use crate::shell::sidebar::foot::new_commands;
use crate::shell::spaces::Adding;
use crate::visual::{Drawn, Result, noted};

/// A folder on the second host that's in no repository, which it refuses as a project.
const NO_REPOSITORY: &str = "/usr";

/// `host`'s project at `root`, a path on that host, added from the row of the host's section: the
/// dialog refuses a folder in no repository first, in the host's own words, then lists `root` and
/// its checkouts, selected under its heading: the checkout. Pictures of the row, the dialog, the
/// refusal and the project listed.
pub(super) fn add_on(
    drawn: &mut Drawn,
    host: HostId,
    root: &Path,
    said: &mut Vec<String>,
) -> Result<WorktreeId> {
    let name = drawn.cx.read(|cx| host_named(host, cx));
    let row = offered(drawn, host, &format!("sidebar-add-project-{name}"))?;
    said.push(format!("{}", drawn.save("add-project-row.png")?.display()));
    click(drawn, row, 1)?;
    let dialog = opened(drawn)?;
    said.push(format!("{}", drawn.save_dialog("add-project.png")?.display()));

    type_path(drawn, &dialog, NO_REPOSITORY)?;
    (drawn.until(PATIENCE, |drawn| Ok(drawn.cx.read(|cx| dialog.read(cx).refused.is_some()))))
        .map_err(|error| format!("{name} didn't refuse {NO_REPOSITORY}: {error}"))?;
    said.push(format!("{}", drawn.save_dialog("add-project-refused.png")?.display()));
    let refused = drawn.cx.read(|cx| dialog.read(cx).refused.clone()).unwrap_or_default();
    said.push(format!("{name} refused {NO_REPOSITORY}: \"{refused}\""));

    let at = typed_in(drawn, (host, &name), &dialog, root)?;
    said.push(format!("{}", drawn.save("added-project.png")?.display()));
    said.push(format!("a project added on {name} from its section, through its workspace service"));
    Ok(at)
}

/// `host`'s second project at `root`, added from New Project on the host, as the + and the File
/// menu offer it once its section lists a project: listed under its heading and selected. A
/// picture of the two listed.
pub(super) fn add_another_on(
    drawn: &mut Drawn,
    host: HostId,
    root: &Path,
    said: &mut Vec<String>,
) -> Result<WorktreeId> {
    let name = drawn.cx.read(|cx| host_named(host, cx));
    let entry = drawn.cx.read(|cx| {
        (new_commands(cx).projects.into_iter())
            .find(|entry| entry.action.partial_eq(&crate::projects::AddProject(host)))
    });
    let entry = entry.ok_or_else(|| format!("the menus offer no New Project on {name}"))?;
    if entry.disabled {
        return Err(format!("\"{}\" is greyed", entry.name));
    }
    act(drawn, entry.action)?;
    let dialog = opened(drawn)?;
    let at = typed_in(drawn, (host, &name), &dialog, root)?;
    said.push(format!("{}", drawn.save("second-project.png")?.display()));
    said.push(format!("a second project added on {name} from \"{}\"", entry.name));
    Ok(at)
}

/// The Add Project dialog, once it's open.
fn opened(drawn: &mut Drawn) -> Result<Entity<AddProjectDialog>> {
    drawn.draw()?;
    (drawn.cx.read(modal::current::<AddProjectDialog>)).ok_or_else(|| "Add Project didn't open".into())
}

/// Types `root` in `dialog` and adds it on `host`, called `name`: once the dialog closed, the
/// project the host listed for it, selected, with its main checkout.
fn typed_in(
    drawn: &mut Drawn,
    (host, name): (HostId, &str),
    dialog: &Entity<AddProjectDialog>,
    root: &Path,
) -> Result<WorktreeId> {
    type_path(drawn, dialog, &root.display().to_string())?;
    let shell = drawn.shell.clone();
    let selected = |drawn: &mut Drawn| {
        drawn.cx.read(|cx| {
            let open = modal::current::<AddProjectDialog>(cx).is_some();
            let project = shell.read(cx).workspace.project().map(|project| project.id.clone());
            project.filter(|project| !open && project.host == host && project.path == root)
        })
    };
    (drawn.until(PATIENCE, |drawn| Ok(selected(drawn).is_some())))
        .map_err(|error| format!("the dialog didn't close on {name}'s project: {error}"))?;
    let at = selected(drawn).ok_or_else(|| format!("{} isn't selected", root.display()))?;
    wait_until(drawn, "the second host's checkouts listed", |drawn| Ok(drawn.select(&at, root)))?;
    Ok(at)
}

/// Draws until `host`'s section lists no project and offers adding one, as the row `row`, which it
/// says the middle of.
fn offered(drawn: &mut Drawn, host: HostId, row: &str) -> Result<Point<Pixels>> {
    let shell = drawn.shell.clone();
    (drawn.until(PATIENCE, |drawn| {
        let open = drawn.cx.read(|cx| {
            (shell.read(cx).host_sections(cx).into_iter()).any(|section| {
                section.host == host && section.projects.is_empty() && section.adding == Adding::Open
            })
        });
        Ok(open && noted(row).is_some())
    }))
    .map_err(|error| format!("the second host's section didn't offer adding a project: {error}"))?;
    noted(row).map(|bounds| bounds.center()).ok_or_else(|| format!("{row} wasn't drawn"))
}

/// Types `path` in the Add Project dialog `dialog`, and presses Enter there.
fn type_path(drawn: &mut Drawn, dialog: &Entity<AddProjectDialog>, path: &str) -> Result<()> {
    let window = (drawn.cx.read(modal::window)).ok_or("Add Project has no window")?;
    (drawn.cx.update_window(window, |_, window, cx| {
        let field = dialog.read(cx).path.clone();
        field.update(cx, |field, cx| field.set_value(path, window, cx));
    }))
    .map_err(|error| error.to_string())?;
    drawn.press(window, "enter")?;
    drawn.draw()
}
