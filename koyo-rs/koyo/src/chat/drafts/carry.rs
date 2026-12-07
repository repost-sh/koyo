//! The drafts of new chats carried over from folders to ids, once, as the app launches
//! (`crate::shell::carry_over`): the builds before kept a new chat's draft by its checkout's
//! folder, and it's kept by its worktree's id now. One of a worktree this machine doesn't list
//! goes, and so does each in a member's file, whose folder is that member's, which no other host
//! can be asked about as the app launches. A thread's draft stays as it is.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{FILE, FOLDER, HOSTS};
use crate::blocking::Blocking;
use crate::kept_file;
use crate::place::before::{Before, Names, Naming};

/// What the builds before kept a new chat's draft under: its checkout's folder.
const BEFORE: &str = "newChat";

/// Carries the drafts kept in the data folder `data` over, this machine's and each member's,
/// where a file keeps a new chat's draft as the builds before did, and writes it again.
pub fn carry(data: &Path, naming: &mut Naming<'_>, may: Blocking<'_>) {
    carry_file(&data.join(FOLDER).join(FILE), Some(naming), may);
    for member in members(data, may) {
        carry_file(&member.join(FOLDER).join(FILE), None, may);
    }
}

/// The folders in the data folder `data` that keep a member's drafts.
fn members(data: &Path, _: Blocking<'_>) -> Vec<PathBuf> {
    let members = std::fs::read_dir(data.join(HOSTS)).into_iter().flatten().flatten();
    members.map(|member| member.path()).collect()
}

/// Carries the drafts' file at `path` over with what `naming` names, this machine's; with none,
/// a member's, each new chat's draft goes.
fn carry_file(path: &Path, naming: Option<&mut Naming<'_>>, may: Blocking<'_>) {
    let Some(listed) = kept_file::read::<Vec<(Value, Value)>>(path, may) else {
        return;
    };
    if !listed.iter().any(|(of, _)| of.get(BEFORE).is_some()) {
        return;
    }
    let names = naming.map(Naming::names);
    let carried: Vec<(Value, Value)> = (listed.into_iter())
        .filter_map(|(of, draft)| Some((carried(of, names)?, draft)))
        .collect();
    if let Some(json) = kept_file::encode(&carried) {
        kept_file::write_atomic(path, &json, may);
        log::info!("carried {} over to worktrees' ids", path.display());
    }
}

/// What `of` is kept by now: a new chat's by the id of the worktree `names` lists at its folder,
/// none for one it doesn't list or with no names; a thread's as it is.
fn carried(of: Value, names: Option<&Names>) -> Option<Value> {
    let Some(folder) = of.get(BEFORE) else {
        return Some(of);
    };
    let folder = serde_json::from_value::<PathBuf>(folder.clone()).ok()?;
    Some(json!({ "newChatOf": names?.id(&Before::Here(folder))? }))
}
