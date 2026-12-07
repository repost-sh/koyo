//! Projects added on the second host as a person adds them, from New Project on the host, the
//! entry the + and the File menu offer for it: the first through the dialog refusing a folder in
//! no repository first, in the host's words; the second at once.

use std::path::Path;

use gpui_kit::Entity;

use super::super::drive::{act, wait_until};
use super::{PATIENCE, host_named};
use crate::modal;
use crate::place::{HostId, Seat};
use crate::projects::AddProject;
use crate::shell::add_project::AddProjectDialog;
use crate::shell::sidebar::foot::new_commands;
use crate::visual::{Drawn, Result};

/// A folder on the second host that's in no repository, which it refuses as a project.
const NO_REPOSITORY: &str = "/usr";

/// `host`'s project at `root`, a path on that host, added from New Project on the host: the
/// dialog refuses a folder in no repository first, in the host's own words, then lists `root`'s
/// project and its checkouts there, its main checkout there selected. Pictures of the dialog, the
/// refusal and the project listed.
pub(super) fn add_on(
    drawn: &mut Drawn,
    host: HostId,
    root: &Path,
    said: &mut Vec<String>,
) -> Result<Seat> {
    let name = drawn.cx.read(|cx| host_named(host, cx));
    let (dialog, entry) = new_project_on(drawn, host)?;
    said.push(format!("{}", drawn.save_dialog("add-project.png")?.display()));

    type_path(drawn, &dialog, NO_REPOSITORY)?;
    (drawn.until(PATIENCE, |drawn| Ok(drawn.cx.read(|cx| dialog.read(cx).refused.is_some()))))
        .map_err(|error| format!("{name} didn't refuse {NO_REPOSITORY}: {error}"))?;
    said.push(format!("{}", drawn.save_dialog("add-project-refused.png")?.display()));
    let refused = drawn.cx.read(|cx| dialog.read(cx).refused.clone()).unwrap_or_default();
    said.push(format!("{name} refused {NO_REPOSITORY}: \"{refused}\""));

    let at = typed_in(drawn, (host, &name), &dialog, root)?;
    said.push(format!("{}", drawn.save("added-project.png")?.display()));
    said.push(format!("a project added on {name} from \"{entry}\", through its workspace service"));
    Ok(at)
}

/// `host`'s second project at `root`, added from New Project on the host: listed and selected. A
/// picture of the two listed.
pub(super) fn add_another_on(
    drawn: &mut Drawn,
    host: HostId,
    root: &Path,
    said: &mut Vec<String>,
) -> Result<Seat> {
    let name = drawn.cx.read(|cx| host_named(host, cx));
    let (dialog, entry) = new_project_on(drawn, host)?;
    let at = typed_in(drawn, (host, &name), &dialog, root)?;
    said.push(format!("{}", drawn.save("second-project.png")?.display()));
    said.push(format!("a second project added on {name} from \"{entry}\""));
    Ok(at)
}

/// Chooses New Project on `host`, as the + and the File menu offer it: the Add Project dialog it
/// opens, and what the entry is called.
fn new_project_on(drawn: &mut Drawn, host: HostId) -> Result<(Entity<AddProjectDialog>, String)> {
    let entry = drawn.cx.read(|cx| {
        (new_commands(cx).projects.into_iter()).find(|entry| entry.action.partial_eq(&AddProject(host)))
    });
    let name = drawn.cx.read(|cx| host_named(host, cx));
    let entry = entry.ok_or_else(|| format!("the menus offer no New Project on {name}"))?;
    if entry.disabled {
        return Err(format!("\"{}\" is greyed", entry.name));
    }
    let called = entry.name.clone();
    act(drawn, entry.action)?;
    Ok((opened(drawn)?, called))
}

/// The Add Project dialog, once it's open.
fn opened(drawn: &mut Drawn) -> Result<Entity<AddProjectDialog>> {
    drawn.draw()?;
    (drawn.cx.read(modal::current::<AddProjectDialog>)).ok_or_else(|| "Add Project didn't open".into())
}

/// Types `root` in `dialog` and adds it on `host`, called `name`: once the dialog closed and the
/// project the host listed for it is selected, its main checkout there, selected too.
fn typed_in(
    drawn: &mut Drawn,
    (host, name): (HostId, &str),
    dialog: &Entity<AddProjectDialog>,
    root: &Path,
) -> Result<Seat> {
    type_path(drawn, dialog, &root.display().to_string())?;
    let shell = drawn.shell.clone();
    let selected = |drawn: &mut Drawn| {
        drawn.cx.read(|cx| {
            let open = modal::current::<AddProjectDialog>(cx).is_some();
            let part = shell.read(cx).workspace.project().and_then(|project| project.part(&host));
            part.map(|part| part.seat.clone()).filter(|seat| !open && seat.path == root)
        })
    };
    (drawn.until(PATIENCE, |drawn| Ok(selected(drawn).is_some())))
        .map_err(|error| format!("the dialog didn't close on {name}'s project: {error}"))?;
    let at = selected(drawn).ok_or_else(|| format!("{} isn't selected", root.display()))?;
    wait_until(drawn, "the second host's checkouts listed", |drawn| Ok(drawn.select(&at, root)))?;
    Ok(at)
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
