//! Keeps a side-by-side macOS app bundle (such as `Koyo Dev.app`) isolated from the release
//! channel's data folder when launched from a shell or terminal inside `Koyo.app`. On macOS,
//! `open` forwards the caller's environment into the launched app and overrides `Info.plist`'s
//! `LSEnvironment`, so a `KOYO_DATA_DIR` inherited from `Koyo.app` would otherwise steer
//! `Koyo Dev.app` onto the release channel's sockets, agent host and `install/current`.

use std::path::{Path, PathBuf};

use crate::blocking::Blocking;

const DATA_DIR_VAR: &str = "KOYO_DATA_DIR";

/// When this process runs from a `.app` bundle whose `Info.plist` sets `LSEnvironment.KOYO_DATA_DIR`
/// to a folder other than [`koyo_daemon::own_data_dir`], and the inherited `KOYO_DATA_DIR` is unset
/// or points at the release channel's `own_data_dir`, restores the bundle's `LSEnvironment` before
/// logging, settings or daemons start. An explicit custom `KOYO_DATA_DIR` (such as a scratch folder
/// for verification) is left untouched.
///
/// # Safety
/// Must be called on the main thread before any other thread is spawned.
pub unsafe fn apply_if_inherited_release(may: Blocking<'_>) {
    let own = koyo_daemon::own_data_dir();
    let current = std::env::var_os(DATA_DIR_VAR);
    if current
        .as_deref()
        .is_some_and(|dir| own.as_deref() != Some(Path::new(dir)))
    {
        return;
    }
    let Some(bundle) = current_bundle() else {
        return;
    };
    let Some(ls_env) = read_ls_environment(&bundle, may) else {
        return;
    };
    let updates = env_overrides(&ls_env, own.as_deref(), current.as_deref(), |key| {
        std::env::var_os(key).is_some()
    });
    for (key, value) in updates {
        // SAFETY: caller guarantees this runs single-threaded at launch before threads spawn.
        unsafe { std::env::set_var(key, value) };
    }
}

fn current_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let named = macos.file_name()? == "MacOS" && contents.file_name()? == "Contents";
    (named && bundle.extension()? == "app").then(|| bundle.to_owned())
}

fn read_ls_environment(bundle: &Path, _: Blocking<'_>) -> Option<Vec<(String, String)>> {
    let bytes = std::fs::read(bundle.join("Contents/Info.plist")).ok()?;
    let root: plist::Value = plist::from_bytes(&bytes).ok()?;
    let ls_env = root.as_dictionary()?.get("LSEnvironment")?.as_dictionary()?;
    let entries = ls_env
        .iter()
        .filter_map(|(key, value)| Some((key.clone(), value.as_string()?.to_owned())))
        .collect();
    Some(entries)
}

fn env_overrides<'a>(
    ls_env: &'a [(String, String)],
    own_data_dir: Option<&Path>,
    current_data_dir: Option<&std::ffi::OsStr>,
    is_set: impl Fn(&str) -> bool,
) -> Vec<(&'a str, &'a str)> {
    let Some(bundle_data_dir) = ls_env
        .iter()
        .find(|(key, _)| key == DATA_DIR_VAR)
        .map(|(_, value)| Path::new(value))
    else {
        return Vec::new();
    };
    if own_data_dir.is_some_and(|own| own == bundle_data_dir) {
        return Vec::new();
    }
    let inherited_release = current_data_dir
        .is_some_and(|current| own_data_dir.is_some_and(|own| Path::new(current) == own));
    if current_data_dir.is_some() && !inherited_release {
        return Vec::new();
    }
    ls_env
        .iter()
        .filter(|(key, _)| key == DATA_DIR_VAR || !is_set(key))
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::Path;

    use super::{DATA_DIR_VAR, env_overrides};

    fn dev_ls_env() -> Vec<(String, String)> {
        vec![
            (
                DATA_DIR_VAR.to_owned(),
                "/Users/dev/Library/Application Support/codes.koyo.desktop.dev".to_owned(),
            ),
            (
                "KOYO_CONFIG_DIR".to_owned(),
                "/Users/dev/Library/Application Support/codes.koyo.desktop.dev".to_owned(),
            ),
            (
                "KOYO_LOG_DIR".to_owned(),
                "/Users/dev/Library/Logs/Koyo Dev".to_owned(),
            ),
        ]
    }

    #[test]
    fn overrides_data_dir_when_inherited_from_release_channel() {
        let own = Path::new("/Users/dev/Library/Application Support/codes.koyo.desktop");
        let ls_env = dev_ls_env();
        let updates = env_overrides(&ls_env, Some(own), Some(own.as_os_str()), |key| {
            key == DATA_DIR_VAR || key == "KOYO_LOG_DIR"
        });
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[0].0, DATA_DIR_VAR);
        assert_eq!(
            updates[0].1,
            "/Users/dev/Library/Application Support/codes.koyo.desktop.dev"
        );
        assert_eq!(updates[1].0, "KOYO_CONFIG_DIR");
    }

    #[test]
    fn preserves_explicit_custom_data_dir() {
        let own = Path::new("/Users/dev/Library/Application Support/codes.koyo.desktop");
        let custom = OsStr::new("/tmp/koyo-verify-lane");
        let ls_env = dev_ls_env();
        let updates = env_overrides(&ls_env, Some(own), Some(custom), |key| {
            key == DATA_DIR_VAR
        });
        assert!(updates.is_empty());
    }

    #[test]
    fn applies_all_bundle_env_vars_when_data_dir_is_unset() {
        let own = Path::new("/Users/dev/Library/Application Support/codes.koyo.desktop");
        let ls_env = dev_ls_env();
        let updates = env_overrides(&ls_env, Some(own), None, |_| false);
        assert_eq!(updates.len(), 3);
    }

    #[test]
    fn does_nothing_when_bundle_declares_no_data_dir() {
        let own = Path::new("/Users/dev/Library/Application Support/codes.koyo.desktop");
        let updates = env_overrides(&[], Some(own), Some(own.as_os_str()), |_| true);
        assert!(updates.is_empty());
    }
}
