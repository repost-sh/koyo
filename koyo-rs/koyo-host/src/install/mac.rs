//! A Mac's install of the build it runs (`docs/remote.md` 7.5): the app bundle a program of Koyo's
//! runs in, cloned into `<data>/install/versions/<release>-<commit>/Koyo.app` and run through
//! `<data>/install/current`, as a Linux host runs its versions. Every job, daemon start, agent's
//! hook and MCP command names the program there ([`super::program`]), which moving, deleting or
//! replacing the app never takes away. A clone on APFS shares the bundle's blocks and keeps its
//! signature. A version no process runs a program from is removed once another is current, as a
//! clone whose bundle was replaced holds blocks of its own.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::raw::c_int;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use super::{Root, flip, folder};
use crate::blocking::Blocking;
use crate::daemons::All;

/// The folder of a data folder its install is kept in.
const INSTALL: &str = "install";
/// What a version's bundle is called, whatever the app's is.
const BUNDLE: &str = "Koyo.app";
/// What a version's folder is set aside as when another build of its commit takes its place,
/// until nothing runs from it.
const REPLACED: &str = ".replaced";

/// The install the data folder `data` keeps.
pub fn root_of(data: &Path) -> Root {
    Root::at(data.join(INSTALL))
}

/// The app bundle the program `executable` runs in: `<x>.app` for
/// `<x>.app/Contents/MacOS/<name>`.
fn bundle_of(executable: &Path) -> Option<&Path> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let shaped = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app";
    shaped.then_some(bundle)
}

/// The path through `root`'s `current` of the program `executable` when it
/// runs in an app bundle; `None` for one that doesn't, a test's or `cargo run`'s.
fn through_current(executable: &Path, root: &Root) -> Option<PathBuf> {
    bundle_of(executable)?;
    let name = executable.file_name()?;
    Some(root.current().join(BUNDLE).join("Contents/MacOS").join(name))
}

/// The path of `executable` that stays the same across versions: through the install of the data
/// folder for a program in an app bundle, its own for one that isn't, whose path is the one it
/// keeps, as one reached through a link from outside a bundle is.
pub(super) fn installed(executable: PathBuf) -> io::Result<PathBuf> {
    if bundle_of(&executable).is_none() {
        return Ok(executable);
    }
    let data = koyo_daemon::data_dir().ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "Koyo has no data folder to keep its install in")
    })?;
    Ok(through_current(&executable, &root_of(&data)).unwrap_or(executable))
}

/// The app bundle this program runs in, by its real path, and the install of its data folder;
/// `None` for a program that isn't in one.
fn this(
    failed: impl Fn(io::Error) -> String,
    _: Blocking<'_>,
) -> Result<Option<(PathBuf, Root)>, String> {
    let executable = std::env::current_exe().and_then(fs::canonicalize).map_err(&failed)?;
    let Some(bundle) = bundle_of(&executable) else {
        return Ok(None);
    };
    let data = koyo_daemon::data_dir().ok_or("Koyo has no data folder to keep its install in.")?;
    Ok(Some((bundle.to_owned(), root_of(&data))))
}

/// Puts the build this program runs in, Koyo's `release`, in place in its data folder's install,
/// unless it's there, has `current` name it, and removes each other version no process runs a
/// program from. Nothing for a program that isn't in an app bundle. Why it couldn't, a sentence.
pub fn keep(release: &str, may: Blocking<'_>) -> Result<(), String> {
    let failed = |error: io::Error| format!("Koyo couldn't keep its install: {error}.");
    let Some((bundle, root)) = this(failed, may)? else {
        return Ok(());
    };
    let version = folder(release, crate::COMMIT);
    put(&root, &version, &bundle, may).map_err(failed)?;
    flip(&root, &version, may).map_err(failed)?;
    prune(&root, &version, may).map_err(failed)
}

/// What the app does as it launches, before anything starts a daemon: keeps its install
/// ([`keep`]), and writes again its daemons' jobs another program or release wrote, as `koyo
/// install` does on Linux (`All::rewrite_stale`). Nothing for a program that isn't in an app
/// bundle, as a test's isn't.
pub fn at_launch(release: &str, may: Blocking<'_>) -> Result<(), String> {
    if this(|error| error.to_string(), may)?.is_none() {
        return Ok(());
    }
    keep(release, may)?;
    let (daemons, manager) = All::of_this_user(may)?;
    (daemons.rewrite_stale(&manager, may))
        .map_err(|error| format!("Koyo couldn't write its daemons' jobs again: {error}."))
}

/// Has `root`'s `version` hold `bundle`, a clone of it, unless the one there is already its: the
/// bundle itself when the program runs from there, or a clone of it, which keeps its executable's
/// size and time.
fn put(root: &Root, version: &str, bundle: &Path, may: Blocking<'_>) -> io::Result<()> {
    let complete = root.version(version);
    if same(bundle, &complete.join(BUNDLE), may)? {
        return Ok(());
    }
    root.remove_partials(may)?;
    let partial = root.partial(version);
    fs::create_dir_all(&partial)?;
    clone(bundle, &partial.join(BUNDLE))?;
    if complete.exists() {
        let aside = format!("{version}{REPLACED}.{}", std::process::id());
        fs::rename(&complete, root.versions().join(aside))?;
    }
    fs::rename(&partial, &complete)
}

/// Whether `installed` is `bundle`, or a clone of it: its executable of the same size and time.
fn same(bundle: &Path, installed: &Path, _: Blocking<'_>) -> io::Result<bool> {
    let installed = match fs::canonicalize(installed) {
        Ok(installed) => installed,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if installed == bundle {
        return Ok(true);
    }
    let stamp = |bundle: &Path| -> io::Result<(u64, std::time::SystemTime)> {
        let meta = fs::metadata(bundle.join("Contents/MacOS/koyo"))?;
        Ok((meta.len(), meta.modified()?))
    };
    match stamp(&installed) {
        Ok(stamped) => Ok(stamped == stamp(bundle)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Clones the folder `from`, all it holds, as `to`, which isn't there yet: on APFS, sharing
/// `from`'s blocks.
fn clone(from: &Path, to: &Path) -> io::Result<()> {
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both are NUL-terminated paths that outlive the call, which only reads them.
    let cloned = unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), 0) };
    if cloned == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Removes each folder of `root`'s versions but `version`'s, the current one, that no process
/// runs a program from.
fn prune(root: &Root, version: &str, may: Blocking<'_>) -> io::Result<()> {
    let entries = match fs::read_dir(root.versions()) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let running = programs_running(may)?;
    for entry in entries {
        let entry = entry?;
        if entry.file_name() == version {
            continue;
        }
        let folder = fs::canonicalize(entry.path())?;
        if !running.iter().any(|program| program.starts_with(&folder)) {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

/// The real path of the program of each process this user may read.
fn programs_running(_: Blocking<'_>) -> io::Result<Vec<PathBuf>> {
    // SAFETY: a null buffer of no size asks only how many processes there are.
    let counted = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let Ok(counted) = usize::try_from(counted) else {
        return Err(io::Error::last_os_error());
    };
    let mut pids: Vec<c_int> = vec![0; counted + 64];
    let bytes = c_int::try_from(pids.len() * size_of::<c_int>()).map_err(io::Error::other)?;
    // SAFETY: `pids` holds `bytes` bytes, which the call writes no more than.
    let listed = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    let Ok(listed) = usize::try_from(listed) else {
        return Err(io::Error::last_os_error());
    };
    Ok(pids[..listed.min(pids.len())].iter().filter_map(|pid| program_of(*pid)).collect())
}

/// The real path of process `pid`'s program, when this user may read it.
fn program_of(pid: c_int) -> Option<PathBuf> {
    let mut path = [0u8; 4096];
    // SAFETY: a buffer of the size the call is told, filled with the path's bytes.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), 4096) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(&path[..length])))
}

#[cfg(test)]
mod tests;
