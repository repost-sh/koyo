//! The route of a stand-in whose execs run for real on this machine ([`Program::Real`]) and
//! whose files are this machine's ([`Standin::here`](super::Standin::here)): every instance runs
//! exactly what it is given, its argv, folder, environment and file paths as they are, as the
//! test's own user, whatever user and group the exec asked for, which the stand-in's requests
//! keep ([`Standin::execs`](super::Standin::execs)).

use std::fs::{self, Permissions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::{Exec, Program, Reply, Request};

fn not_found() -> Reply {
    Reply::Error(404, "not found".to_owned())
}

/// Answers an exec or the files API, of any instance, here.
pub(super) fn answer(request: &Request) -> Reply {
    let path = request.path().to_owned();
    let Some((_, rest)) =
        (path.strip_prefix("/1.0/instances/")).and_then(|rest| rest.split_once('/'))
    else {
        return not_found();
    };
    match (request.method.as_str(), rest) {
        ("POST", "exec") => match Exec::of(request) {
            Some(exec) => Reply::Exec(real(exec)),
            None => Reply::Error(400, "An exec that doesn't read".to_owned()),
        },
        (_, "files") => files(request),
        _ => not_found(),
    }
}

/// `exec`, run for real here, exactly as it asks.
pub(super) fn real(exec: Exec) -> Program {
    Program::Real {
        argv: exec.argv,
        environment: exec.environment,
        cwd: PathBuf::from(exec.cwd),
    }
}

/// The files API on the path `request` names, here.
pub(super) fn files(request: &Request) -> Reply {
    match request.query("path") {
        Some(path) => file(request.method.as_str(), Path::new(&path), request),
        None => Reply::Error(400, "Missing path argument".to_owned()),
    }
}

/// The files API on `path`: a file read, written or deleted, or a folder made, as Incus's root
/// does them; a file written or a folder made is given its mode when it's new, and one that was
/// there keeps its own, as Incus keeps it.
fn file(method: &str, path: &Path, request: &Request) -> Reply {
    let done = Reply::Sync(json!({}));
    let failed = |error: &io::Error| match error.kind() {
        ErrorKind::NotFound => not_found(),
        _ => Reply::Error(500, "the stand-in's file system refused".to_owned()),
    };
    let mode = (request.header("X-Incus-mode")).and_then(|mode| u32::from_str_radix(mode, 8).ok());
    let moded = |mode: Option<u32>| match mode {
        Some(mode) => fs::set_permissions(path, Permissions::from_mode(mode)),
        None => Ok(()),
    };
    match (method, request.header("X-Incus-type")) {
        ("GET", _) if path.is_dir() => Reply::File(b"[]", "directory"),
        ("GET", _) => fs::read(path).map_or_else(|error| failed(&error), Reply::Read),
        ("POST", Some("directory")) => match fs::create_dir(path).and_then(|()| moded(mode)) {
            Ok(()) => done,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => done,
            Err(error) => failed(&error),
        },
        ("POST", _) => {
            let new = !path.exists();
            let written = fs::write(path, &request.body)
                .and_then(|()| moded(mode.filter(|_| new)));
            written.map_or_else(|error| failed(&error), |()| done)
        }
        ("DELETE", _) => {
            let removed = if path.is_dir() {
                fs::remove_dir(path)
            } else {
                fs::remove_file(path)
            };
            removed.map_or_else(|error| failed(&error), |()| done)
        }
        _ => not_found(),
    }
}
