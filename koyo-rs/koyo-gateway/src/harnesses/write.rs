//! Writing here what another device changed: a file whole, atomically, its folders made as
//! needed, through a link where the listed name is one (`koyo_accounts::fsutil`), keeping the
//! mode the file had but whether it runs as a program, which the record says; a file removed,
//! the file a link there leads to with it, and each folder that leaves empty up to the listed
//! folder, which stays; and the `mcpServers` of Claude Code's global config spliced in under
//! Claude Code's own lock (`koyo_accounts::claude_config`), every other key of it as it was.
//!
//! A link is the person's way of keeping one file in one place: a change to it is a change to
//! the file it leads to, wherever that is, and its removal removes that file and the link.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use koyo_accounts::{Env, claude_config, fsutil};

use super::list::MCP_SERVERS_KEY;

/// The mode a file written here for the first time gets.
const NEW_FILE: u32 = 0o644;

/// Writes `contents` at `path`, whole, a program to run if `executable`: run by whoever may
/// read it.
pub fn put(env: &Env, path: &Path, contents: &[u8], executable: bool) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        fsutil::create_dir_all(env, folder).map_err(|error| error.to_string())?;
    }
    let target = fsutil::publish_target(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let mode = fs::metadata(&target).map_or(NEW_FILE, |meta| meta.permissions().mode() & 0o7777);
    let mode = if executable {
        mode | ((mode & 0o444) >> 2)
    } else {
        mode & !0o111
    };
    fsutil::atomic_write_mode(env, path, contents, mode).map_err(|error| error.to_string())
}

/// Removes the file at `path`, and each folder that leaves empty up to `top`, which stays.
pub fn remove(path: &Path, top: Option<&Path>) -> io::Result<()> {
    let target = fsutil::publish_target(path)?;
    gone(fs::remove_file(&target))?;
    if target != path {
        gone(fs::remove_file(path))?;
    }
    let Some(top) = top else {
        return Ok(());
    };
    let mut folder = path.parent();
    while let Some(dir) = folder.filter(|dir| *dir != top && dir.starts_with(top)) {
        if !remove_empty(dir) {
            break;
        }
        folder = dir.parent();
    }
    Ok(())
}

/// Removes the folder `dir` if it's empty, and a link there with the folder it leads to:
/// whether it went.
fn remove_empty(dir: &Path) -> bool {
    let link = fs::symlink_metadata(dir).is_ok_and(|meta| meta.file_type().is_symlink());
    if !link {
        return fs::remove_dir(dir).is_ok();
    }
    let Ok(target) = fs::canonicalize(dir) else {
        return false;
    };
    fs::remove_dir(&target).is_ok() && fs::remove_file(dir).is_ok()
}

/// What's already gone counts as removed.
fn gone(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Sets the `mcpServers` of Claude Code's global config to the JSON `contents`, or takes it out
/// for `None`.
pub fn mcp_servers(env: &Env, contents: Option<&[u8]>) -> Result<(), String> {
    let value = contents
        .map(serde_json::from_slice)
        .transpose()
        .map_err(|error| format!("the pool's mcpServers isn't JSON: {error}"))?;
    claude_config::write_key(env, MCP_SERVERS_KEY, value).map_err(|error| error.to_string())
}
