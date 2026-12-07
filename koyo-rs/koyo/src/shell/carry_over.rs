//! The kept files carried over from host and path to keys and ids, once (`docs/hosts.md` 3.2).
//! The builds before kept a project by its main checkout and a worktree by its folder: released
//! builds this machine's alone, development builds of hosts another host's too. As the app
//! launches, before anything reads them, each file kept so is carried over by the module it's
//! of, and written again in the form that names a project by its key and a worktree by its id,
//! so it's done once. What names a project or a worktree of this machine's is named as this
//! machine's workspace service names it, which it's asked only then (`place::before::Naming`);
//! the rest goes, another host's too, as no other host can be asked as the app launches, and
//! only development builds kept any. It's the shell's as the shell reaches each module that
//! keeps a file.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::App;
use koyo_workspace_control::{Client, OwnWorkspace};

use crate::blocking::Blocking;
use crate::place::before::Naming;
use super::kept;
use crate::{browser, chat, history, settings, workspace_service};

#[cfg(test)]
mod tests;

/// Carries the settings file at `settings` and the files in the app's data folder over, each
/// that's kept as the builds before kept it, asking this machine's service, `workspace`, what
/// it names their projects and worktrees if one is.
pub fn carry(
    settings: Option<&Path>,
    workspace: Option<&(OwnWorkspace, Arc<Client>)>,
    cx: &App,
    may: Blocking<'_>,
) {
    let carried = workspace_service::carried(cx).to_vec();
    let ask = || {
        (workspace.map(|(own, client)| workspace_service::names(own, client, may)))
            .unwrap_or_default()
    };
    let data = settings::data_dir();
    carry_files((settings, data.as_deref()), &carried, &mut Naming::new(ask), may);
}

/// Carries the settings file at `settings` and the files in the data folder `data` over, each
/// that's kept as the builds before kept it, with what `naming` names; `carried` are the main
/// checkouts of the projects this launch carried into this machine's service.
fn carry_files(
    (settings, data): (Option<&Path>, Option<&Path>),
    carried: &[PathBuf],
    naming: &mut Naming<'_>,
    may: Blocking<'_>,
) {
    if let Some(settings) = settings {
        settings::carry::carry(settings, naming, may);
    }
    if let Some(data) = data {
        kept::carry::carry(data, naming, may);
        history::carry::carry(data, naming, may);
        chat::drafts::carry::carry(data, naming, may);
        browser::profiles::carry::carry(data, carried, naming, may);
    }
}
