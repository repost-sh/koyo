//! The colour themes, drawn: a terminal printing the sixteen colours a program names by number,
//! the Appearance settings and the Acknowledgements of whose work they are, in Andromeda and Kanso Pearl, Koyo's own, and in Catppuccin Mocha and
//! Latte, saved as PNGs in `.artifacts/qa/themes/`, with the colours each theme gives the window.
//! The window is drawn solid, the transparency slider at its right end, so the terminal's ground
//! is the theme's exactly, as a phone draws it.
//!
//! ```sh
//! mkdir -p .artifacts/t/home .artifacts/t/tmp && touch .artifacts/t/home/.zshrc &&
//!   HOME=$PWD/.artifacts/t/home TMPDIR=$PWD/.artifacts/t/tmp \
//!   KOYO_DATA_DIR=$PWD/.artifacts/t KOYO_CONFIG_DIR=$PWD/.artifacts/qa/themes/config \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-themes
//! ```

use std::process::ExitCode;
use std::time::{Duration, Instant};

use gpui_kit::Action;
use koyo_themes::Theme;

use super::drive::{act, focused, in_focus, type_line, wait};
use super::{own_daemon, scratch_repository, select_repository, stop_own_daemon};
use crate::navigation::SettingsPage;
use crate::projects::read_worktrees;
use crate::settings;
use crate::shell::NewTerminal;
use crate::theme::{self, UseDarkTheme, UseLightTheme};
use crate::visual::{Drawn, Result};

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/themes";

/// The themes drawn: Koyo's own, and another family's.
const THEMES: [&str; 4] = ["andromeda-default", "kanso-pearl", "catppuccin-mocha", "catppuccin-latte"];

/// A line of the eight colours as grounds, a line of their bright forms, and the six that aren't
/// grey as text, then the word the check waits for.
const SWATCH: &str = r"clear; for i in 0 1 2 3 4 5 6 7; do printf '\033[4%sm    ' $i; done; printf '\033[0m\n'; for i in 0 1 2 3 4 5 6 7; do printf '\033[10%sm    ' $i; done; printf '\033[0m\n\033[31mred \033[32mgreen \033[33myellow \033[34mblue \033[35mmagenta \033[36mcyan\033[0m plain\n'; echo shown-colours";

/// How long a theme picked gets to reach the terminal's frame before it's drawn.
const TAKEN_IN: Duration = Duration::from_secs(1);

pub fn run() -> ExitCode {
    crate::visual::run(draw)
}

fn draw() -> Result<Vec<String>> {
    crate::sight::count_unseen(true);
    let term = own_daemon()?;
    let repo = scratch_repository(OUT, "A scratch repository for the themes.\n")?;
    let mut drawn = Drawn::open_in(OUT)?;
    select_repository(&mut drawn, &repo, read_worktrees(&repo))?;
    let mut said = Vec::new();
    let found = shots(&mut drawn, &mut said);
    stop_own_daemon(&mut drawn, term, &mut said);
    found.map(|()| said)
}

fn shots(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    act(drawn, Box::new(NewTerminal))?;
    wait(drawn, "the prompt", |text| !text.trim().is_empty())?;
    focused(drawn)?;
    in_focus(drawn)?;
    type_line(drawn, "export PS1='$ '")?;
    type_line(drawn, SWATCH)?;
    wait(drawn, "the colours", |text| {
        text.lines().any(|line| line.trim() == "shown-colours")
    })?;
    for id in THEMES {
        let theme = pick(drawn, id)?;
        said.push(format!("{}", drawn.save(&format!("terminal-{id}.png"))?.display()));
        said.push(drawn.cx.update(|cx| colours(theme, cx)));
    }
    let shell = drawn.shell.clone();
    drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, |shared, cx| {
                shared.open_settings_page(shell.win, Some(SettingsPage::Appearance), cx);
            });
        });
    });
    for id in THEMES {
        pick(drawn, id)?;
        said.push(format!("{}", drawn.save(&format!("settings-{id}.png"))?.display()));
    }
    drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, |shared, cx| {
                shared.open_settings_page(shell.win, Some(SettingsPage::Acknowledgements), cx);
            });
        });
    });
    said.push(format!("{}", drawn.save("acknowledgements.png")?.display()));
    Ok(())
}

/// Picks the theme `id` names, in its appearance, and gives the terminal the time to take it in.
fn pick(drawn: &mut Drawn, id: &str) -> Result<&'static Theme> {
    let theme = Theme::find(id).ok_or_else(|| format!("no theme {id}"))?;
    let appearance: &dyn Action = if theme.dark {
        &UseDarkTheme
    } else {
        &UseLightTheme
    };
    drawn.cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.themes.pick(theme);
            settings.themes.opacity = 1.;
        });
        cx.dispatch_action(appearance);
    });
    let start = Instant::now();
    drawn.until(TAKEN_IN * 5, |_| Ok(start.elapsed() >= TAKEN_IN))?;
    Ok(theme)
}

/// What `theme` gives the window, as the palette has it on screen.
fn colours(theme: &Theme, cx: &gpui_kit::App) -> String {
    let p = theme::palette(cx);
    let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
    format!(
        "{}: ground {}, text {}, accent {} (palette {:?}), red {}, green {}",
        theme.name,
        hex(theme.colors.background),
        hex(theme.colors.foreground),
        hex(theme.colors.accent),
        p.accent,
        hex(theme.colors.palette[1]),
        hex(theme.colors.palette[2]),
    )
}
