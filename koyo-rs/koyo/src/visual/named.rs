//! The visual check the app's arguments name, run instead of the app (`main.rs`): each check is
//! a mode of the app, as `visual.rs` says, named by an argument of its own.

use std::process::ExitCode;

use crate::{
    accounts, browser, chat, chat_backdrop, devices, go_to_file, launcher, right_panel,
    settings_view, shell, terminals,
};

/// Runs the visual check the arguments name, if they name one: in the data folder
/// `KOYO_DATA_DIR` names, never the person's. A check is the app started for a picture, and in
/// the person's folder it would carry their kept files over to this build's and put this
/// build's daemons in place of theirs: one named with no folder of its own fails, saying so.
pub fn run_named() -> Option<ExitCode> {
    let checks = std::env::args().any(|arg| arg.starts_with("--visual-check"));
    if checks && std::env::var_os("KOYO_DATA_DIR").is_none() {
        let own_folder = Err("set KOYO_DATA_DIR, so the check stays out of the app's data".into());
        return Some(super::run(|| own_folder));
    }
    let named = |name: &str| std::env::args().any(|arg| arg == name);
    if named("--visual-check-finder") {
        return Some(go_to_file::visual::run());
    }
    if named("--visual-check-launcher") {
        return Some(launcher::visual::run());
    }
    if let Some(run) = std::env::args().find_map(|arg| settings_view::visual::check(&arg)) {
        return Some(run());
    }
    if let Some(draw) = std::env::args().find_map(|arg| chat::visual::check(&arg)) {
        return Some(super::run(draw));
    }
    if named("--visual-check-chat-backdrop") {
        return Some(chat_backdrop::visual::run());
    }
    #[cfg(target_os = "macos")]
    if named("--visual-check-native-controls") {
        return Some(settings_view::native_visual::run());
    }
    if named("--visual-check-accounts") {
        return Some(accounts::visual::run());
    }
    if named("--visual-check-themes") {
        return Some(terminals::visual::themes::run());
    }
    if named("--visual-check-downloads") {
        return Some(browser::check_downloads());
    }
    if named("--visual-check-sidebar") {
        return Some(shell::sidebar::visual::run());
    }
    if named("--visual-check-environment") {
        return Some(right_panel::environment::visual::run());
    }
    if named("--visual-check-devices-serve") {
        return Some(devices::visual::serve::run());
    }
    if named("--visual-check-devices") {
        return Some(devices::visual::run());
    }
    if named("--visual-check-terminal") {
        return Some(terminals::visual::run());
    }
    if named("--visual-check-terminal-look") {
        return Some(terminals::visual::look::run());
    }
    if named("--visual-check-opencode") {
        return Some(terminals::visual::opencode::run());
    }
    if let Some(code) = terminals::visual::hosts::check() {
        return Some(code);
    }
    #[cfg(target_os = "macos")]
    if named("--visual-check-switcher") {
        return Some(shell::check_switcher());
    }
    None
}
