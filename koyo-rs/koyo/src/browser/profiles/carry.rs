//! The browser profiles carried over from host and path to keys, once, as they're read at launch
//! (`docs/hosts.md` 3.2): the builds before kept the profile each project's pages use in a map
//! keyed by the project's main checkout, and it's listed by the project's key now; a project
//! this machine's service doesn't list goes. With no profiles kept yet, as the first time a build
//! with profiles starts, the profile each project kept of its own before profiles had names is
//! brought over (`Profiles::bring_over`), for the projects this launch carried into this
//! machine's workspace service.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{OnProfile, Profiles};
use crate::blocking::Blocking;
use crate::kept_file;
use crate::place::before::Naming;

#[cfg(test)]
mod tests;

/// Carries `value`, the profiles as they're read, over with what `naming` names, if they're kept
/// as the builds before kept them, by each project's main checkout: whether they were.
pub(super) fn carried(value: &mut Value, naming: &Naming<'_>) -> bool {
    let Some(projects) = value.get_mut("projects").filter(|projects| projects.is_object()) else {
        return false;
    };
    let Value::Object(by_folder) = std::mem::take(projects) else {
        return false;
    };
    let listed = (by_folder.into_iter()).filter_map(|(folder, profile)| {
        let on = OnProfile {
            project: naming.key(Path::new(&folder))?.clone(),
            profile: profile.as_str()?.to_owned(),
        };
        serde_json::to_value(on).ok()
    });
    *projects = Value::Array(listed.collect());
    true
}

/// With no profiles kept at `path` yet, the own profile of each of `carried`, by its main
/// checkout, the projects this launch carried into this machine's service, that the engine's
/// profiles beside it keep a folder of, brought over and written there: once, as there are none
/// kept yet. None when there's nothing to bring over.
pub(super) fn brought_over(
    path: &Path,
    carried: &[PathBuf],
    naming: &Naming<'_>,
    may: Blocking<'_>,
) -> Option<Profiles> {
    if carried.is_empty() || path.exists() {
        return None;
    }
    let projects: Vec<_> = (carried.iter())
        .filter_map(|folder| {
            let project = naming.project(folder)?;
            Some((folder.clone(), project.key.clone(), project.name.clone()))
        })
        .collect();
    let root = super::super::engine::profiles_in(path.parent()?);
    let mut profiles = Profiles::default();
    profiles.bring_over(&projects, |id| koyo_browser_host::keeps_profile(&root, id));
    if let Some(json) = kept_file::encode(&profiles) {
        kept_file::write_atomic(path, &json, may);
    }
    Some(profiles)
}
