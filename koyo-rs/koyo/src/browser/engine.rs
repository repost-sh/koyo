//! The browser engine the panes run on: the browser host, CEF and its helpers, packaged by
//! `script/browser-engine` and carried in the app's bundle rather than installed on demand.
//!
//! ```text
//! Koyo.app/Contents/MacOS/koyo                          # the app
//! Koyo.app/Contents/Frameworks/Koyo Browser Host.app    # the engine, CEF inside
//! <data>/browser/profiles/                              # CEF's root cache, a folder a profile
//! ```
//!
//! The engine runs in Koyo's own process (`browser/native`), and its helpers start only when
//! Koyo runs from the bundle that holds it, as a packaged Koyo does (`script/bundle`), and the
//! debug build as `script/dev-bundle` lays it out. A bare binary (`cargo run`, `script/dev`)
//! shows no page. Tests start the engine `script/browser-engine` packaged in the checkout as a
//! process of its own (`packaged`).

use std::path::{Path, PathBuf};

use gpui_kit::{App, Global};
use koyo_browser_host::embedded::{DataFolder, Loaded};

use crate::blocking::Blocking;
use crate::settings;

/// Why a page can't be shown by a Koyo that isn't run from its bundle.
const UNBUNDLED: &str = "Pages need Koyo run from its bundle, which holds the browser engine: \
                         script/dev-bundle makes one of the debug build.";

/// The browser engine loaded into Koyo's process as Koyo started ([`load`]), or why there's none:
/// what the host starts on.
pub struct LoadedEngine(Result<Loaded, String>);

impl Global for LoadedEngine {}

/// Loads the framework of the browser engine Koyo's bundle carries into Koyo's process
/// (`koyo_browser_host::embedded::load`): what the host starts on later, or why there's none.
///
/// # Safety
///
/// As `koyo_browser_host::embedded::load`: no other thread may be running, nor may one have been.
pub unsafe fn load(may: Blocking<'_>) -> LoadedEngine {
    let engine = std::env::current_exe().map_or(Err(UNBUNDLED), |exe| engine_beside(&exe, may));
    let engine = engine.map_err(str::to_owned);
    // SAFETY: no other thread runs, as the caller promises.
    LoadedEngine(engine.and_then(|engine| unsafe { koyo_browser_host::embedded::load(engine) }))
}

/// The engine loaded into this app's process as it started, or why there's none: an app other
/// than Koyo's own, as a visual check runs, loads none.
#[cfg_attr(
    test,
    expect(
        dead_code,
        reason = "tests start a host process of their own, on no engine loaded in theirs"
    )
)]
pub fn loaded(cx: &App) -> Result<Loaded, String> {
    let loaded = cx
        .try_global::<LoadedEngine>()
        .map(|LoadedEngine(loaded)| loaded.clone());
    loaded.unwrap_or_else(|| Err(UNBUNDLED.to_owned()))
}

/// The engine a packaged app carries beside `executable`: the host app in the bundle's
/// `Contents/Frameworks`, CEF inside, built with the app, so it needs no manifest. With none
/// there, Koyo isn't run from its bundle.
fn engine_beside(executable: &Path, _: Blocking<'_>) -> Result<PathBuf, &'static str> {
    let contents = executable.parent().and_then(Path::parent);
    let engine = contents.map(|contents| contents.join("Frameworks/Koyo Browser Host.app"));
    engine.filter(|engine| engine.is_dir()).ok_or(UNBUNDLED)
}

/// The folder of the browsing profiles (cookies, storage, caches): the engine's root.
#[cfg_attr(
    test,
    expect(
        dead_code,
        reason = "tests keep their pages' profiles in a folder of their own, the one `TestLaunch` names"
    )
)]
pub fn profiles() -> Option<PathBuf> {
    settings::data_dir().map(|data| profiles_in(&data))
}

/// The engine's root in the data folder `data`.
pub(super) fn profiles_in(data: &Path) -> PathBuf {
    data.join("browser").join("profiles")
}

/// Whose data folder the engine's root `profiles` is in: Koyo's own when it's the root in
/// Koyo's own data folder ([`koyo_daemon::own_data_dir`]), as Chromium's own data directory is
/// its default one.
#[cfg_attr(
    test,
    expect(dead_code, reason = "tests start a host process of their own, which keeps Chromium's protection on")
)]
pub fn data_folder(profiles: &Path) -> DataFolder {
    data_folder_given(profiles, koyo_daemon::own_data_dir().as_deref())
}

/// Whose data folder `profiles` is in, Koyo's own data folder being `own`.
fn data_folder_given(profiles: &Path, own: Option<&Path>) -> DataFolder {
    if own.is_some_and(|own| profiles_in(own) == profiles) {
        DataFolder::Own
    } else {
        DataFolder::Other
    }
}

/// The engines `script/browser-engine` packaged in the checkout, which tests run a host
/// process of: where they are, and which of them this app can talk to.
///
/// ```text
/// <engine>/engine.json                 # version, cef, ipc, target, host
/// <engine>/Koyo Browser Host.app       # the host, CEF in its Frameworks
/// ```
#[cfg(test)]
pub mod packaged {
    use std::path::{Path, PathBuf};

    use serde::Deserialize;

    /// What the app reads of `engine.json`.
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Manifest {
        /// The host IPC protocol version.
        ipc: u32,
        /// The host executable, relative to the engine folder.
        host: String,
    }

    /// The manifest in `folder`, when it names an engine this app can talk to.
    fn manifest(folder: &Path) -> Option<Manifest> {
        let text = std::fs::read_to_string(folder.join("engine.json")).ok()?;
        serde_json::from_str::<Manifest>(&text).ok().filter(|manifest| {
            manifest.ipc == koyo_browser_ipc::PROTOCOL && !manifest.host.is_empty()
        })
    }

    /// The host executable in the engine at `folder`, when the engine is one this app can use.
    pub(super) fn host_in(folder: &Path) -> Option<PathBuf> {
        let manifest = manifest(folder)?;
        let host = folder.join(manifest.host);
        host.is_file().then_some(host)
    }

    /// The host executable of the engine the tests run on: the one in the folder
    /// `KOYO_BROWSER_ENGINE` names, else the newest packaged in the checkout.
    pub fn host() -> Option<PathBuf> {
        if let Some(folder) = std::env::var_os("KOYO_BROWSER_ENGINE") {
            return host_in(Path::new(&folder));
        }
        let root = Path::new(env!("KOYO_TARGET_DIR")).join("browser-engine");
        let mut versions: Vec<PathBuf> = std::fs::read_dir(root)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.join("engine.json").is_file())
                    .collect()
            })
            .unwrap_or_default();
        versions.sort();
        versions.iter().rev().find_map(|folder| host_in(folder))
    }
}

#[cfg(test)]
mod tests {
    use super::packaged::host_in;
    use super::*;
    use crate::test_support::{scratch, write};

    fn engine(folder: &Path, ipc: u32) {
        write(folder, "Host.app/Contents/MacOS/Host", b"");
        let manifest = format!(
            r#"{{"version": "1.0.0", "ipc": {ipc}, "host": "Host.app/Contents/MacOS/Host"}}"#
        );
        write(folder, "engine.json", manifest.as_bytes());
    }

    #[test]
    fn an_engine_folder_names_its_host_when_it_speaks_our_protocol() {
        let root = scratch("browser-engine");
        engine(&root.join("ours"), koyo_browser_ipc::PROTOCOL);
        engine(&root.join("older"), koyo_browser_ipc::PROTOCOL - 1);
        assert_eq!(
            host_in(&root.join("ours")),
            Some(root.join("ours/Host.app/Contents/MacOS/Host"))
        );
        assert_eq!(host_in(&root.join("older")), None);
        assert_eq!(host_in(&root.join("missing")), None);
    }

    /// The root Koyo keeps in its own data folder is its own, whether `KOYO_DATA_DIR` is unset
    /// or names that folder; one in a folder `KOYO_DATA_DIR` names elsewhere isn't.
    #[test]
    fn only_the_root_in_koyos_own_data_folder_is_its_own() {
        let base = Path::new("/Users/someone/Library/Application Support");
        let own = base.join(koyo_daemon::APP_ID);
        let other = base.join("elsewhere");
        let root = |data: &Path| data.join("browser/profiles");
        assert_eq!(data_folder_given(&root(&own), Some(&own)), DataFolder::Own);
        assert_eq!(data_folder_given(&root(&other), Some(&own)), DataFolder::Other);
        assert_eq!(data_folder_given(&own, Some(&own)), DataFolder::Other, "the data folder itself");
        assert_eq!(data_folder_given(&root(&own), None), DataFolder::Other, "no data folder");
    }

    #[test]
    fn a_bundled_app_carries_its_engine_in_its_frameworks_and_one_that_isnt_says_pages_need_it() {
        let root = scratch("browser-engine-bundle");
        let exe = root.join("Koyo.app/Contents/MacOS/Koyo");
        let beside = |exe: &Path| crate::blocking::in_test(|may| engine_beside(exe, may));
        assert_eq!(beside(&exe), Err(UNBUNDLED));
        let engine = "Koyo.app/Contents/Frameworks/Koyo Browser Host.app";
        write(&root, &format!("{engine}/Contents/Info.plist"), b"");
        assert_eq!(beside(&exe), Ok(root.join(engine)));
    }
}
