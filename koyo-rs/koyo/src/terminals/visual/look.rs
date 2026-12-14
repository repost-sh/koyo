//! A terminal tab drawing what the phone's render proof shows, saved as PNGs in
//! `.artifacts/qa/terminal-look/`, to set the Mac's drawing beside the phone's: Claude Code's
//! banner, a box-drawn table, a powerline prompt, emoji and CJK text, each printed from the file
//! of that name in the folder `KOYO_LOOK_FIXTURES` names, then htop.
//!
//! ```sh
//! mkdir -p .artifacts/t/home .artifacts/t/tmp && touch .artifacts/t/home/.zshrc &&
//!   HOME=$PWD/.artifacts/t/home TMPDIR=$PWD/.artifacts/t/tmp \
//!   KOYO_DATA_DIR=$PWD/.artifacts/t KOYO_CONFIG_DIR=$PWD/.artifacts/qa/terminal-look/config \
//!   KOYO_LOOK_FIXTURES=$PWD/.artifacts/qa/evidence/phone-ui/render/fixtures \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-terminal-look
//! ```

use std::process::ExitCode;

use super::drive::{act, focused, in_focus, press, type_line, wait};
use super::{own_daemon, scratch_repository, select_repository, stop_own_daemon};
use crate::projects::read_worktrees;
use crate::shell::NewTerminal;
use crate::visual::{Drawn, Result};

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/terminal-look";

pub fn run() -> ExitCode {
    crate::visual::run(draw)
}

fn draw() -> Result<Vec<String>> {
    let fixtures = std::env::var("KOYO_LOOK_FIXTURES")
        .map_err(|error| format!("set KOYO_LOOK_FIXTURES to the proof's fixtures: {error}"))?;
    crate::sight::count_unseen(true);
    let term = own_daemon()?;
    let repo = scratch_repository(OUT, "A scratch repository for the terminal's look.\n")?;
    let mut drawn = Drawn::open_in(OUT)?;
    select_repository(&mut drawn, &repo, read_worktrees(&repo))?;
    let mut said = Vec::new();
    let found = shots(&mut drawn, &fixtures, &mut said);
    stop_own_daemon(&mut drawn, term, &mut said);
    found.map(|()| said)
}

fn shots(drawn: &mut Drawn, fixtures: &str, said: &mut Vec<String>) -> Result<()> {
    act(drawn, Box::new(NewTerminal))?;
    wait(drawn, "the prompt", |text| !text.trim().is_empty())?;
    focused(drawn)?;
    in_focus(drawn)?;
    type_line(drawn, "export PS1='$ '")?;
    for name in ["claude", "table", "powerline", "emoji"] {
        let shown = format!("shown-{name}");
        type_line(drawn, &format!("clear; cat {fixtures}/{name}.txt; echo {shown}"))?;
        wait(drawn, &shown, |text| text.lines().any(|line| line.trim() == shown))?;
        said.push(format!("{}", drawn.save(&format!("{name}.png"))?.display()));
    }
    type_line(drawn, "clear; /opt/homebrew/bin/htop")?;
    wait(drawn, "htop", |text| text.contains("Load average"))?;
    said.push(format!("{}", drawn.save("htop.png")?.display()));
    press(drawn, "q")?;
    Ok(())
}
