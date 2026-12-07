//! The General settings page drawn as the app draws it, its Keyboard section with the arrows'
//! repeat on and off, in the light theme and the dark, the Appearance page with its fonts as
//! they first show and with others picked, the Agent desktop page with one grant held and one
//! not, a chat in the fake provider's words at the ends of the text size's slider and in other
//! fonts, and the Chat page down its length as a host with both providers' own CLIs says
//! them, saved as PNGs in `.artifacts/qa/settings/`:
//!
//! ```sh
//! mkdir -p .artifacts/c/tmp &&
//!   KOYO_AGENT_PROVIDER=fake KOYO_DATA_DIR=$PWD/.artifacts/c TMPDIR=$PWD/.artifacts/c/tmp \
//!   KOYO_CONFIG_DIR=$PWD/.artifacts/qa/settings/config KOYO_LOG_DIR=$PWD/.artifacts/c/logs \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-settings
//! ```

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use gpui_kit::{Action, Modifiers};
use koyo_agent::protocol::cli::{CliStatus, Setup};
use koyo_agent::protocol::methods::ProviderStatus;

use super::SettingsPage;
use crate::files::Place;
use crate::key_repeat::KeyRepeat;
use crate::providers::KnownProvider;
use crate::test_support::{self, cli_said};
use crate::settings::{self, CHAT_SIZES, Fonts, LARGEST_CHAT_SIZE};
use crate::theme::{UseDarkTheme, UseLightTheme};
use crate::visual::{Drawn, Result, checkout, noted};

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/settings";
/// How much longer than it waits for a wait may go on, with the app slow to draw.
const PATIENCE: Duration = Duration::from_secs(20);
/// How long the chat gets to take in what the fake provider says back.
const ANSWERED_IN: Duration = Duration::from_secs(4);
/// What's told to the chat, whose answer says it back as Markdown.
const SAID: &str = "a paragraph with **bold** and `inline code` in it.

## A heading

```rust
fn main() {
    let arrow = \"a -> b != c\";
}
```

- One
- Two
";

/// The check `word` asks for: these pages', or Remote access's
/// (`super::remote_access::visual`).
pub fn check(word: &str) -> Option<fn() -> ExitCode> {
    match word {
        "--visual-check-settings" => Some(run),
        "--visual-check-remote-access" => Some(super::remote_access::visual::run),
        _ => None,
    }
}

/// Draws the pictures and says where they are, or why it couldn't.
fn run() -> ExitCode {
    crate::visual::run(draw)
}

fn draw() -> Result<Vec<String>> {
    let mut drawn = Drawn::open_on_checkout(OUT, &[])?;
    let shell = drawn.shell.clone();
    drawn.cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.key_repeat = KeyRepeat::default();
            settings.fonts = Fonts::default();
        });
        shell.update(cx, |shell, cx| {
            shell.open_settings_page(Some(SettingsPage::General), cx);
        });
    });
    let mut saved = Vec::new();
    let themes: [(&dyn Action, &str); 2] = [(&UseLightTheme, "light"), (&UseDarkTheme, "dark")];
    for (theme, name) in themes {
        drawn.cx.update(|cx| {
            cx.dispatch_action(theme);
            settings::update(cx, |settings| settings.key_repeat.enabled = true);
        });
        saved.push(drawn.save(&format!("general-{name}.png"))?);
        drawn.cx.update(|cx| {
            settings::update(cx, |settings| settings.key_repeat.enabled = false);
        });
        saved.push(drawn.save(&format!("general-repeat-off-{name}.png"))?);
    }
    drawn.cx.update(|cx| {
        cx.dispatch_action(&UseLightTheme);
        shell.update(cx, |shell, cx| {
            shell.open_settings_page(Some(SettingsPage::Appearance), cx);
        });
    });
    saved.push(drawn.save("appearance.png")?);
    saved.push(agent_desktop(&mut drawn)?);
    drawn.cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.fonts = Fonts {
                interface: Some("Georgia".to_owned()),
                code: Some("Menlo".to_owned()),
                chat_size: LARGEST_CHAT_SIZE,
            };
        });
    });
    saved.push(drawn.save("appearance-picked.png")?);
    saved.extend(chat_in_its_sizes(&mut drawn)?);
    saved.extend(file_in_its_fonts(&mut drawn)?);
    saved.extend(chat_page(&mut drawn)?);
    Ok((saved.iter())
        .map(|path| format!("saved {}", path.display()))
        .collect())
}

/// A chat with something said in it, at each end of the slider, at the default, and in other
/// fonts.
fn chat_in_its_sizes(drawn: &mut Drawn) -> Result<Vec<PathBuf>> {
    drawn.chat_saying(&checkout()?, SAID)?;
    drawn
        .cx
        .update(|cx| settings::update(cx, |settings| settings.fonts = Fonts::default()));
    let start = Instant::now();
    drawn.until(ANSWERED_IN + PATIENCE, |_| {
        Ok(start.elapsed() >= ANSWERED_IN)
    })?;

    let mut saved = Vec::new();
    let default = Fonts::default().chat_size;
    for size in [default, CHAT_SIZES[0], LARGEST_CHAT_SIZE] {
        let fonts = Fonts {
            chat_size: size,
            ..Fonts::default()
        };
        drawn
            .cx
            .update(|cx| settings::update(cx, |settings| settings.fonts = fonts));
        saved.push(drawn.save(&format!("chat-{size}.png"))?);
    }
    let fonts = Fonts {
        interface: Some("Georgia".to_owned()),
        code: Some("Menlo".to_owned()),
        chat_size: default,
    };
    drawn
        .cx
        .update(|cx| settings::update(cx, |settings| settings.fonts = fonts));
    saved.push(drawn.save("chat-picked.png")?);
    Ok(saved)
}

/// A file in the editor in the bundled font, then another picked while it's open, which an
/// editor that kept its font from when it opened wouldn't take in.
fn file_in_its_fonts(drawn: &mut Drawn) -> Result<Vec<PathBuf>> {
    let (window, shell) = (drawn.window, drawn.shell.clone());
    drawn
        .cx
        .update(|cx| settings::update(cx, |settings| settings.fonts = Fonts::default()));
    (drawn.cx)
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.view_file(
                    Place::file("koyo-rs/koyo/src/settings/fonts.rs"),
                    window,
                    cx,
                );
            });
        })
        .map_err(|error| error.to_string())?;
    let start = Instant::now();
    drawn.until(ANSWERED_IN + PATIENCE, |_| {
        Ok(start.elapsed() >= ANSWERED_IN)
    })?;
    drawn.pause()?;
    let mut saved = vec![drawn.save("file-bundled.png")?];
    drawn.cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.fonts.code = Some("Menlo".to_owned());
        });
    });
    saved.push(drawn.save("file-picked.png")?);
    Ok(saved)
}

/// What a host says of `provider`, ready, with `cli` if its chats can run in its own CLI, and
/// with `instructions` added to its chats in Koyo's chat view.
fn said(provider: KnownProvider, instructions: &str, cli: Option<CliStatus>) -> ProviderStatus {
    let mut said = cli_only(provider, cli);
    if let Some(chat_view) = &mut said.chat_view {
        chat_view.instructions = Some(instructions.to_owned());
    }
    said
}

/// What a host says of `provider`, ready, with `cli` if its chats can run in its own CLI.
fn cli_only(provider: KnownProvider, cli: Option<CliStatus>) -> ProviderStatus {
    ProviderStatus { executable: None, ..test_support::said(provider, cli) }
}

/// The Chat page from its top to its end, with what a host says of Claude Code, whose CLI
/// takes Koyo's tools and instructions, of Antigravity, whose CLI Koyo isn't set up in, and of
/// `OpenCode`, whose chats run in its CLI only. The launch command is as long as the host's, which
/// names each of Koyo's tools.
fn chat_page(drawn: &mut Drawn) -> Result<Vec<PathBuf>> {
    let tools = ["app_status", "project_list", "worktree_list", "tab_list", "chat_list"];
    let allowed: Vec<String> = (tools.iter().cycle().take(35))
        .map(|tool| format!("mcp__koyo__{tool}"))
        .collect();
    let hosted = "Koyo shows your replies as Markdown, and opens a link to a file in a tab when \
                  it's clicked.\n\nKoyo's own tools, the koyo MCP server, drive the window the \
                  person is looking at: use them rather than other tools.\n- A worktree: \
                  worktree_create.\n- A web page: tab_open with `kind: \"browser\"`.";
    let in_cli = "Koyo's own tools, the koyo MCP server, drive the window the person is looking \
                  at: use them rather than other tools.\n- A worktree: worktree_create.\n- A web \
                  page: tab_open with `kind: \"browser\"`.";
    let claude = CliStatus {
        adds: vec![
            "--mcp-config=/Users/person/Library/Koyo/agents/cli/claude/mcp.json".to_owned(),
            format!("--allowedTools={}", allowed.join(",")),
            "--append-system-prompt-file".to_owned(),
            "/Users/person/Library/Koyo/agents/cli/claude/instructions.md".to_owned(),
            "--plugin-dir".to_owned(),
            "/Users/person/Library/Koyo/agents/cli/claude/plugin".to_owned(),
        ],
        arguments: vec!["--permission-mode".to_owned(), "bypassPermissions".to_owned()],
        instructions: Some(in_cli.to_owned()),
        marks_title: true,
        ..cli_said("/Users/person/.local/bin/claude")
    };
    let antigravity = CliStatus {
        adds: vec![
            "--settings".to_owned(),
            "/Users/person/Library/Koyo/agents/cli/antigravity/settings.json".to_owned(),
        ],
        arguments: vec!["--dangerously-skip-permissions".to_owned()],
        setup: Some(Setup::Needed),
        ..cli_said("/Users/person/.local/bin/agy")
    };
    let opencode = CliStatus {
        adds: vec!["--standalone".to_owned()],
        arguments: vec!["--auto".to_owned()],
        instructions: Some(in_cli.to_owned()),
        takes_choices: false,
        ..cli_said("/opt/homebrew/bin/opencode")
    };
    let statuses = vec![
        said(KnownProvider::Claude, hosted, Some(claude)),
        said(KnownProvider::Antigravity, hosted, Some(antigravity)),
        cli_only(KnownProvider::Opencode, Some(opencode)),
    ];
    let shell = drawn.shell.clone();
    drawn.cx.update(|cx| {
        settings::update(cx, |settings| settings.fonts = Fonts::default());
        test_support::agents_said(statuses, cx);
        shell.update(cx, |shell, cx| shell.open_settings_page(Some(SettingsPage::Chat), cx));
    });
    let mut saved = vec![drawn.save("chat-page-closed.png")?];
    let window = drawn.window;
    for (opens, name) in [
        ("agent-claude-details-opens", "chat-page-claude.png"),
        ("agent-antigravity-details-opens", "chat-page-antigravity.png"),
        ("agent-opencode-details-opens", "chat-page-opencode.png"),
        ("koyo-instructions-opens", "chat-page-instructions.png"),
    ] {
        let chevron = noted(opens).ok_or("a row's chevron isn't drawn")?.center();
        (drawn.cx).simulate_click(window, chevron, Modifiers::default());
        saved.push(drawn.save(name)?);
        let chevron = noted(opens).ok_or("a row's chevron isn't drawn")?.center();
        (drawn.cx).simulate_click(window, chevron, Modifiers::default());
        drawn.draw()?;
    }
    drawn.cx.update(|cx| cx.dispatch_action(&UseDarkTheme));
    let chevron = noted("agent-claude-details-opens").ok_or("a row's chevron isn't drawn")?;
    (drawn.cx).simulate_click(window, chevron.center(), Modifiers::default());
    saved.push(drawn.save("chat-page-claude-dark.png")?);
    Ok(saved)
}

/// The agent desktop's page with one grant held and one not, each marked.
fn agent_desktop(drawn: &mut Drawn) -> Result<PathBuf> {
    let (shell, desk) = (drawn.shell.clone(), drawn.cx.update(|cx| crate::agent_desktop::desk(cx)));
    let stands = |drawn: &mut Drawn, state, grants| {
        drawn.cx.update(|cx| {
            desk.update(cx, |desk, cx| {
                (desk.state, desk.grants) = (state, grants);
                cx.notify();
            });
        });
    };
    let grants = crate::agent_desktop::Grants {
        accessibility: true,
        screen_recording: false,
    };
    stands(drawn, crate::agent_desktop::State::Running, Some(grants));
    drawn.cx.update(|cx| shell.update(cx, |shell, cx| shell.open_settings_page(Some(SettingsPage::AgentDesktop), cx)));
    let saved = drawn.save("agent-desktop.png");
    stands(drawn, crate::agent_desktop::State::Off, None);
    drawn.cx.update(|cx| shell.update(cx, |shell, cx| shell.open_settings_page(Some(SettingsPage::Appearance), cx)));
    saved
}
