//! The browser profiles carried over from host and path to keys, once, as the app launches
//! (`crate::shell::carry_over`): the builds before kept the profile each project's pages use in a
//! map keyed by the project's main checkout, and it's listed by the project's key now; a project
//! this machine doesn't list goes. With no profiles kept yet, as the first time a build with
//! profiles starts, the profile each project kept of its own before profiles had names is brought
//! over (`Profiles::bring_over`), for the projects this launch carried into this machine's
//! workspace service.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{FILE, Profiles};
use crate::blocking::Blocking;
use crate::kept_file;
use crate::place::before::{Before, Naming};

/// Carries the profiles kept in the data folder `data` over, if they're kept as the builds
/// before kept them, and writes them again; with none kept yet, brings over the own profiles
/// of `carried`, the main checkouts of the projects this launch carried into this machine's
/// service.
pub fn carry(data: &Path, carried: &[PathBuf], naming: &mut Naming<'_>, may: Blocking<'_>) {
    let path = data.join(FILE);
    if !path.exists() {
        bring_over(data, carried, naming, may);
        return;
    }
    let Some(mut value) = kept_file::read::<Value>(&path, may) else {
        return;
    };
    let Some(Value::Object(by_folder)) = value.get_mut("projects").map(std::mem::take) else {
        return;
    };
    let names = naming.names();
    let listed = (by_folder.into_iter()).filter_map(|(folder, profile)| {
        let key = names.key(&Before::Here(folder.into()))?;
        Some(json!({ "project": key, "profile": profile }))
    });
    value["projects"] = Value::Array(listed.collect());
    if let Some(json) = kept_file::encode(&value) {
        kept_file::write_atomic(&path, &json, may);
        log::info!("carried {} over to projects' keys", path.display());
    }
}

/// Brings over the own profile of each of `carried`, by its main checkout, that the engine's
/// profiles in the data folder `data` keep a folder of, and writes the profiles: once, as there
/// are none kept yet.
fn bring_over(data: &Path, carried: &[PathBuf], naming: &mut Naming<'_>, may: Blocking<'_>) {
    if carried.is_empty() {
        return;
    }
    let names = naming.names();
    let projects: Vec<_> = (carried.iter())
        .filter_map(|folder| {
            let (project, _) = names.project(&Before::Here(folder.clone()))?;
            Some((folder.clone(), project.key.clone(), project.name.clone()))
        })
        .collect();
    let root = super::super::engine::profiles_in(data);
    let mut profiles = Profiles::default();
    profiles.bring_over(&projects, |id| koyo_browser_host::keeps_profile(&root, id));
    if let Some(json) = kept_file::encode(&profiles) {
        kept_file::write_atomic(&data.join(FILE), &json, may);
    }
}
