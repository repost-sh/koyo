//! Koyo's files in a container's home, written through Incus each time the container starts
//! (`docs/cloud.md` 3.3, 3.5): Koyo's terminal resources, its terminfo and shell integration, in
//! `<home>/.koyo/terminal/{terminfo,resources}`; and Koyo's profile, `<home>/.koyo/profile`,
//! which every login shell loads through the base's `/etc/profile.d/koyo.sh`: the project's
//! environment as `nix print-dev-env` made it (`environment.sh`), then the harnesses' own
//! configuration folders in the container's home, and Koyo's copies of them, the server's, first
//! on the `PATH`. And git's identity, written in the container's repository when it's made.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use koyo_daemon::harnesses::Copies;
use koyo_place::{Container, Place};
use koyo_workspace_control::Identity;

use crate::cloud::exec::plain;

/// Koyo's folder in a container's home.
pub fn koyo_folder(container: &Container) -> String {
    format!("{}/.koyo", container.home())
}

/// The project's environment in a container, as `nix print-dev-env` made it.
pub fn environment_file(container: &Container) -> String {
    format!("{}/environment.sh", koyo_folder(container))
}

/// Writes Koyo's profile in `container`'s home, `data` being the server's data folder, where
/// Koyo's copies of the harnesses are.
pub fn profile(container: &Container, data: &Path) -> Result<(), String> {
    let folder = koyo_folder(container);
    plain(container, &["mkdir", "-p", "--", &folder], "/")?;
    let written = container.write(
        &format!("{folder}/profile"),
        profile_text(container.home(), data).as_bytes(),
        0o644,
    );
    written.map_err(|error| error.to_string())
}

/// Koyo's profile for a container whose home is `home`, `data` being the server's data folder.
pub fn profile_text(home: &str, data: &Path) -> String {
    let mut text = String::from(
        "[ -r \"$HOME/.koyo/environment.sh\" ] && . \"$HOME/.koyo/environment.sh\"\n",
    );
    for (name, value) in Copies::at(home).given().vars {
        let _ = writeln!(text, "export {name}={}", quoted(&value));
    }
    let programs: Vec<String> = (Copies::in_data(data).given().path.iter())
        .map(|folder| folder.to_string_lossy().into_owned())
        .collect();
    let _ = writeln!(text, "export PATH={}:\"$PATH\"", quoted(&programs.join(":")));
    text
}

/// `value` in single quotes, as `sh` reads it back.
fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Writes Koyo's terminal resources, as the terminal engine keeps them on the server, into
/// `container`'s home.
pub fn terminal(container: &Container) -> Result<(), String> {
    let unread = |error: io::Error| format!("Couldn't read the terminal's resources: {error}");
    let terminfo = koyo_term_engine::terminfo_dir().map_err(unread)?;
    let resources = koyo_term_engine::shell_integration_dir().map_err(unread)?;
    let into = format!("{}/terminal", koyo_folder(container));
    let mut folders = Vec::new();
    let mut files = Vec::new();
    for (from, to) in [(terminfo, "terminfo"), (resources, "resources")] {
        let to = format!("{into}/{to}");
        walk(&from, &to, &mut folders, &mut files).map_err(unread)?;
    }
    let mut argv = vec!["mkdir", "-p", "--"];
    argv.extend(folders.iter().map(String::as_str));
    plain(container, &argv, "/")?;
    for (path, from, mode) in files {
        let bytes = fs::read(&from).map_err(unread)?;
        (container.write(&path, &bytes, mode)).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The folders and files under `from`, here, each as it goes under `to` in the container: the
/// folders, `to` first; and each file, with where it's read from and its mode.
fn walk(
    from: &Path,
    to: &str,
    folders: &mut Vec<String>,
    files: &mut Vec<(String, PathBuf, u32)>,
) -> io::Result<()> {
    folders.push(to.to_owned());
    let mut entries: Vec<_> = fs::read_dir(from)?.collect::<io::Result<_>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let into = format!("{to}/{}", entry.file_name().to_string_lossy());
        let metadata = fs::metadata(&path)?;
        if metadata.is_dir() {
            walk(&path, &into, folders, files)?;
        } else {
            let executable = metadata.permissions().mode() & 0o111 != 0;
            files.push((into, path, if executable { 0o755 } else { 0o644 }));
        }
    }
    Ok(())
}

/// Has the container's repository at `repository` commit as `identity`.
pub fn identity(container: &Container, repository: &str, identity: &Identity) -> Result<(), String> {
    let place = Place::Container(container.clone());
    let repo = koyo_git::Repo::open(&place, Path::new(repository)).map_err(|error| error.message)?;
    repo.set_identity(&identity.name, &identity.email)
        .map_err(|error| error.message)
}
