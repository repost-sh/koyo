//! The launcher's Chat kind in a real window (`docs/new-tab.md`): the real shell off screen on
//! this repository's own checkout, ⌘T and Tab as typed, then ← and → as typed, a picture of the
//! launcher after each, saved in `.artifacts/qa/launcher/`. The host is taken to have found
//! Claude Code and Antigravity installed, each with a CLI of its own, and `OpenCode`, whose chats
//! run in its CLI only. It says where the new chat opens after each key, as the settings have it.
//!
//! ```sh
//! Q=$PWD/.artifacts/qa/launcher && mkdir -p $Q/tmp &&
//!   KOYO_AGENT_PROVIDER=fake KOYO_DATA_DIR=$Q/data TMPDIR=$Q/tmp KOYO_CONFIG_DIR=$Q/config \
//!   KOYO_LOG_DIR=$Q/logs script/cargo run -p koyo --features visual-check -- \
//!   --visual-check-launcher
//! ```

use std::process::ExitCode;

use super::chat_in;
use crate::modal;
use crate::providers::KnownProvider;
use crate::test_support::agents;
use crate::visual::{self, Drawn, Result};

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/launcher";

/// Runs the check and says what it found, or why it failed.
pub fn run() -> ExitCode {
    visual::run(check)
}

fn check() -> Result<Vec<String>> {
    let mut drawn = Drawn::open_on_checkout(OUT, &[])?;
    drawn.cx.update(|cx| {
        let clis = [
            (KnownProvider::Claude, "/bin/claude"),
            (KnownProvider::Antigravity, "/bin/agy"),
            (KnownProvider::Opencode, "/opt/homebrew/bin/opencode"),
        ];
        agents(&clis, cx);
    });
    drawn.cx.simulate_keystrokes(drawn.window, "cmd-t");
    drawn.cx.run_until_parked();
    let mut lines = Vec::new();
    for (key, picture) in [
        ("tab", "chat.png"),
        ("right", "right.png"),
        ("right", "right-twice.png"),
        ("right", "right-thrice.png"),
        ("right", "opencode.png"),
        ("left", "left.png"),
    ] {
        pressed(&mut drawn, key)?;
        let place = drawn.cx.read(|cx| chat_in::current(cx).map(chat_in::ChatIn::label));
        let saved = drawn.save_dialog(picture)?;
        lines.push(format!("{key}: a new chat opens in {place:?}; {}", saved.display()));
    }
    Ok(lines)
}

/// Presses `key` in the launcher, and lets what it does settle.
fn pressed(drawn: &mut Drawn, key: &'static str) -> Result<()> {
    let launcher = (drawn.cx.read(modal::window)).ok_or("⌘T opened no launcher")?;
    drawn.press(launcher, key)?;
    drawn.cx.run_until_parked();
    Ok(())
}
