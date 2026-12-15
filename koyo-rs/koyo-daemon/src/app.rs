//! The app's folder, where its daemons, its relays and the app itself agree to find its data:
//! `~/Library/Application Support/codes.koyo.desktop` on macOS, or wherever `KOYO_DATA_DIR`
//! points; and a path any variable of the environment names ([`env_path`]), and a folder of this
//! user's ([`user_dir`]), each taken by an absolute path alone.

use std::io;
use std::path::{Path, PathBuf};

/// The app's id, its folder under the platform's data folder.
pub const APP_ID: &str = "codes.koyo.desktop";
/// The app's id while the project's domain was koyo.dev, and its folder's name until a build
/// under [`APP_ID`] moves it (the app's `former_name`).
pub const FORMER_APP_ID: &str = "dev.koyo.desktop";

/// The app's data folder: `KOYO_DATA_DIR` when set, else its own ([`own_data_dir`]); `None`
/// when `KOYO_DATA_DIR` is set to a path that isn't absolute ([`env_path`]), never the app's own
/// in place of the one it names, or when the platform has no data folder for this user.
pub fn data_dir() -> Option<PathBuf> {
    env_path("KOYO_DATA_DIR").ok()?.or_else(own_data_dir)
}

/// The path the environment variable `name` names, `None` when it isn't set. Only an absolute
/// path is taken: a relative one would name one place from the folder the process starts in,
/// another once it works in a folder of its own (`work_in`), as the app and each daemon do, and
/// another again to each process it's handed to.
///
/// # Errors
/// `InvalidInput` when the variable is set to a path that isn't absolute.
pub fn env_path(name: &str) -> io::Result<Option<PathBuf>> {
    let Some(value) = std::env::var_os(name) else {
        return Ok(None);
    };
    let path = PathBuf::from(value);
    if path.is_absolute() {
        return Ok(Some(path));
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{name} is {}, not an absolute path", path.display()),
    ))
}

/// The home folder of the user this process runs as: `HOME`, or the user database's while
/// `HOME` is unset or empty, as [`dirs::home_dir`] finds it, by an absolute path alone
/// ([`user_dir`]).
///
/// # Errors
/// `InvalidInput` when `HOME` is set to a path that isn't absolute.
pub fn home_dir() -> io::Result<Option<PathBuf>> {
    user_dir(dirs::home_dir)
}

/// The folder of the user this process runs as that `find` finds, `dirs::home_dir`,
/// `dirs::data_dir` or another of `dirs`'s, each of them `HOME` or one under it; `None` where
/// there's none. Only an absolute one is taken, for [`env_path`]'s reason: a relative `HOME`
/// names none of them, never another folder in its place.
///
/// # Errors
/// `InvalidInput` when the folder found isn't absolute, as under a `HOME` that isn't.
pub fn user_dir(find: fn() -> Option<PathBuf>) -> io::Result<Option<PathBuf>> {
    match find() {
        Some(dir) if !dir.is_absolute() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "this user's folder {} isn't an absolute path: HOME isn't one",
                dir.display()
            ),
        )),
        found => Ok(found),
    }
}

/// The app's own data folder: [`app_folder`] in the platform's data folder (Application Support
/// on macOS), the [`data_dir`] of a run no `KOYO_DATA_DIR` points elsewhere. A folder
/// `KOYO_DATA_DIR` names is the app's own only when it is this one, as Chromium's own data
/// directory is the default one and no other (`chrome::IsUsingDefaultDataDirectory`). `None`
/// when the platform has no data folder for this user, or `HOME` isn't absolute ([`user_dir`]).
pub fn own_data_dir() -> Option<PathBuf> {
    user_dir(dirs::data_dir).ok()?.map(|dir| app_folder(&dir))
}

/// The app's folder in the platform's data folder `base`: [`APP_ID`]'s, or [`FORMER_APP_ID`]'s
/// while only that one is there. The app moves the former folder once no older Koyo runs on
/// it; until then this build, its relays and its command line find the person's data, and
/// that Koyo, where that Koyo keeps it, rather than starting over in an empty folder the move
/// could no longer go to.
pub fn app_folder(base: &Path) -> PathBuf {
    let ours = base.join(APP_ID);
    let former = base.join(FORMER_APP_ID);
    if !ours.exists() && former.is_dir() {
        former
    } else {
        ours
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_former_folder_is_the_apps_only_while_it_alone_is_there() {
        let base = Path::new(env!("KOYO_TARGET_DIR"))
            .join("test-paths")
            .join(format!("app-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(app_folder(&base), base.join(APP_ID), "a first start's");
        std::fs::create_dir(base.join(FORMER_APP_ID)).unwrap();
        assert_eq!(app_folder(&base), base.join(FORMER_APP_ID), "not moved yet");
        std::fs::create_dir(base.join(APP_ID)).unwrap();
        assert_eq!(
            app_folder(&base),
            base.join(APP_ID),
            "its own, once it's there"
        );
        std::fs::remove_dir_all(&base).unwrap();
    }
}
