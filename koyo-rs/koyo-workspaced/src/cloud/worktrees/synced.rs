//! The server copy's synced harness files in a worktree's container (`docs/cloud.md` 3.3, E4,
//! E7): what the gateway took from the main machine into Koyo's copies on the server
//! (`koyo_gateway::copy`), written into the container's home each time it starts and each time
//! the server copy's change while it runs (`keeper`). A file is written through Incus, its
//! folders made first with one plain `mkdir -p`, as a write makes none, only when it isn't what
//! was last written there, which the container keeps in `<home>/.koyo/synced.json`; one the copy
//! no longer has is removed, and one that couldn't be read is left as it is. A key of a file a
//! harness shares with other programs, `mcpServers` of Claude Code's global config, is spliced
//! in by Koyo's own program in the container, run as `koyo` with the harnesses' folders there and
//! the key's JSON on its input, never its command line, under Claude Code's own lock, so it never
//! writes over what a Claude Code running there writes.

use std::collections::{BTreeMap, BTreeSet};

use koyo_daemon::harnesses::Copies;
use koyo_gateway::copy::{self, Placed, SyncedFile};
use koyo_place::{Config, Container};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::setup::koyo_folder;
use crate::cloud::exec::{plain, plain_given};
use crate::service::Service;

/// The words after Koyo's program's own that splice a key in (`crate::splice`).
pub const SPLICE: &str = "splice";

/// What was last written of a synced file into a container: where, none for a key spliced in;
/// the hash of what it held; whether it ran as a program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Was {
    path: Option<String>,
    sha256: String,
    executable: bool,
}

impl Was {
    fn of(file: &SyncedFile) -> Was {
        Was {
            path: match &file.placed {
                Placed::File(path) => Some(path.clone()),
                Placed::Key => None,
            },
            sha256: format!("{:x}", Sha256::digest(&file.bytes)),
            executable: file.executable,
        }
    }
}

impl Service {
    /// Writes into `container` each of the server copy's synced files that isn't what was last
    /// written there, and removes those the copy no longer has.
    pub(crate) fn sync(&self, container: &Container) -> Result<(), String> {
        let copy = copy::of_copy(&self.host.data_dir)?;
        let kept = format!("{}/synced.json", koyo_folder(container));
        let was: BTreeMap<String, Was> = match container.read(&kept) {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Ok(None) => BTreeMap::new(),
            Err(error) => return Err(error.to_string()),
        };
        let home = container.home();
        let changed: Vec<&SyncedFile> = (copy.files.iter())
            .filter(|file| was.get(&file.name) != Some(&Was::of(file)))
            .collect();
        let folders: BTreeSet<String> = (changed.iter())
            .filter_map(|file| match &file.placed {
                Placed::File(path) => Some(format!("{home}/{path}")),
                Placed::Key => None,
            })
            .filter_map(|path| Some(path.rsplit_once('/')?.0.to_owned()))
            .collect();
        if !folders.is_empty() {
            let mut argv = vec!["mkdir", "-p", "--"];
            argv.extend(folders.iter().map(String::as_str));
            plain(container, &argv, "/")?;
        }
        for file in changed {
            let before = was.get(&file.name);
            self.write_synced(container, file, before)?;
        }
        let now: BTreeMap<String, Was> = (copy.files.iter())
            .map(|file| (file.name.clone(), Was::of(file)))
            .collect();
        let mut written = now.clone();
        for (name, before) in was.iter().filter(|(name, _)| !now.contains_key(*name)) {
            if copy.unknown(name) {
                written.insert(name.clone(), before.clone());
                continue;
            }
            match &before.path {
                Some(path) => gone(container.remove(&format!("{home}/{path}")))?,
                None => self.splice(container, name, None)?,
            }
        }
        let text = serde_json::to_vec_pretty(&written).map_err(|error| error.to_string())?;
        container.write(&kept, &text, 0o644).map_err(|error| error.to_string())
    }

    /// Writes `file` into `container`, `before` what was last written of it: a file replaced, or
    /// made anew where it runs as a program and didn't, or the other way, so its mode follows; a
    /// key spliced in.
    fn write_synced(
        &self,
        container: &Container,
        file: &SyncedFile,
        before: Option<&Was>,
    ) -> Result<(), String> {
        let Placed::File(path) = &file.placed else {
            return self.splice(container, &file.name, Some(&file.bytes));
        };
        let at = format!("{}/{path}", container.home());
        if before.is_some_and(|before| before.executable != file.executable) {
            gone(container.remove(&at))?;
        }
        let mode = if file.executable { 0o755 } else { 0o644 };
        (container.write(&at, &file.bytes, mode)).map_err(|error| error.to_string())
    }

    /// Has Koyo's own program splice `value`, the JSON of the listed key `name`, into `container`,
    /// or take it out for `None`.
    fn splice(&self, container: &Container, name: &str, value: Option<&[u8]>) -> Result<(), String> {
        let program = self.own.program.to_string_lossy();
        let mut argv = vec![program.as_ref()];
        argv.extend(self.own.words.iter().map(String::as_str));
        argv.extend([SPLICE, name]);
        let given: Config = Copies::at(container.home()).given().vars.into_iter().collect();
        let input = value.unwrap_or_default();
        (plain_given(container, &argv, container.home(), (&given, input)))
            .map(drop)
            .map_err(|error| format!("Couldn't splice {name} in: {error}"))
    }
}

/// What's already gone counts as removed.
fn gone(removed: Result<(), koyo_place::IncusError>) -> Result<(), String> {
    match removed {
        Err(error) if !error.is_not_found() => Err(error.to_string()),
        _ => Ok(()),
    }
}
