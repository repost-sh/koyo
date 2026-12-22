//! A chat in `OpenCode`'s own CLI, opened as a person opens one (`docs/chat.md` C15): ⌘T, Tab to
//! the launcher's Chat kind, which reaches the host, then → until the new chat opens on
//! `OpenCode`, which runs its chats in its CLI alone (`docs/new-tab.md`); the first message typed
//! there opens the chat's tab, whose terminal draws `OpenCode` while the turn works and once it
//! answered; a
//! second message asks it to use Koyo's own tools, and a third to ask the person a question,
//! which it then waits on them for. Each step saved as a PNG in
//! `.artifacts/qa/opencode/`, with what the chat's CLI reported to Koyo.
//!
//! It runs on the real agent host, the real terminal daemon and the `opencode` the login
//! shell finds, which has to answer. The model that answers is the one `OpenCode`'s own
//! configuration names, or the one `KOYO_CHECK_OPENCODE_CONFIG` names: `OpenCode` configuration
//! the check gives the chat in `OpenCode`'s Environment setting (`OPENCODE_CONFIG_CONTENT`), as a
//! person would, which Koyo's own joins. The window is off screen, which the check counts as
//! seen (`sight::count_unseen`), so the chat's terminal makes frames. The daemon and the host
//! run in the check's data folder, which starts without a host, as a person's first does:
//!
//! ```sh
//! Q=$PWD/.artifacts/qa/opencode && rm -rf $Q/data && mkdir -p $Q/tmp &&
//!   script/agent-host && script/cargo build -p koyo --features visual-check &&
//!   KOYO_CHECK_OPENCODE_CONFIG='{"model":"…"}' \
//!   TMPDIR=$Q/tmp KOYO_DATA_DIR=$Q/data KOYO_CONFIG_DIR=$Q/config \
//!   koyo-rs/target/debug/koyo --visual-check-opencode
//! ```

use std::process::ExitCode;
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, Entity, Focusable as _};
use koyo_agent::cli::{CliChatState, CliChatSummary};
use koyo_term::TerminalView;
use koyo_agent::harness;

use super::drive::type_line;
use super::{own_daemon, scratch_repository, select_repository, stop_own_daemon};
use crate::model::{CliChatPane, Win};
use crate::projects::read_worktrees;
use crate::settings::{self, Harness, Settings};
use crate::visual::{Drawn, Result, checkout, stop_host};

/// The word the agent host knows the `opencode` harness by.
const OPENCODE: &str = harness::Harness::Opencode.word();

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/opencode";
/// How long the host gets to say how `OpenCode` stands.
const HOST: Duration = Duration::from_secs(60);
/// How long a turn of its model gets to answer.
const TURN: Duration = Duration::from_secs(240);
/// What the scratch repository's README says, which the first answer reads.
const README: &str = "The OpenCode check's scratch repository: its codename is Heron.\n";
const ASK: &str = "Read README.md and tell me, in one sentence, the codename it gives.";
const ASK_TOOLS: &str = "Use the koyo_app_status tool, then tell me in one sentence which \
                         project Koyo has selected.";
const ASK_BACK: &str = "Use the question tool to ask me whether I prefer red or blue, and wait \
                        for my answer.";

pub fn run() -> ExitCode {
    crate::visual::run(draw)
}

fn draw() -> Result<Vec<String>> {
    if std::env::var_os("KOYO_AGENT_PROVIDER").is_some() {
        return Err("unset KOYO_AGENT_PROVIDER: the check runs OpenCode on the real host".into());
    }
    let term = own_daemon()?;
    let repo = scratch_repository(OUT, README)?;
    crate::sight::count_unseen(true);
    let mut drawn = Drawn::open_in(OUT)?;
    select_repository(&mut drawn, &repo, read_worktrees(&repo))?;
    let mut said = Vec::new();
    let found = chat(&mut drawn, &mut said);
    stop_own_daemon(&mut drawn, term, &mut said);
    stop_host(&mut said);
    found.map(|()| said)
}

/// The chat opened with a first message, answered, then asked to use Koyo's tools.
fn chat(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let own_folders = opencode_folders()?;
    drawn.cx.update(|cx| {
        let given = std::env::var("KOYO_CHECK_OPENCODE_CONFIG").ok();
        settings::update(cx, |settings| {
            let environment = &mut settings.chat_cli_mut(harness::Harness::Opencode).cli.environment;
            environment.extend(own_folders.clone());
            if let Some(given) = given {
                environment.insert("OPENCODE_CONFIG_CONTENT".to_owned(), given);
            }
        });
    });
    let launcher = launcher_on_opencode(drawn, said)?;
    drawn.cx.simulate_input(launcher, ASK);
    drawn.press(launcher, "enter")?;
    drawn.draw()?;
    let chat = cli_chat(drawn)?;
    drawn.until(HOST, |drawn| Ok(text(drawn, &chat).is_ok_and(|text| text.contains("Build"))))
        .map_err(|error| format!("waiting for OpenCode to draw: {error}"))?;
    reported(drawn, &chat, "the turn at work", |summary| summary.state == CliChatState::Working)?;
    said.push(format!("at work: {}", drawn.save("working.png")?.display()));
    let answered = reported(drawn, &chat, "the answer", |summary| {
        summary.state == CliChatState::Idle && summary.said.is_some()
    })?;
    said.push(format!(
        "answered, titled {:?}, said {:?}: {}",
        answered.title,
        answered.said,
        drawn.save("answered.png")?.display(),
    ));
    let screen = text(drawn, &chat)?;
    if !screen.contains("Heron") {
        return Err(format!("the answer doesn't give the README's codename: {screen:?}"));
    }

    say(drawn, &chat, ASK_TOOLS)?;
    let first = answered.said;
    let tools = reported(drawn, &chat, "the answer that used Koyo's tools", |summary| {
        summary.state == CliChatState::Idle && summary.said.is_some() && summary.said != first
    })?;
    let screen = text(drawn, &chat)?;
    said.push(format!(
        "asked to use Koyo's tools, it said {:?}; the screen names app_status: {}; {}",
        tools.said,
        screen.contains("app_status"),
        drawn.save("koyo-tools.png")?.display(),
    ));

    say(drawn, &chat, ASK_BACK)?;
    reported(drawn, &chat, "the question put to the person", |summary| {
        summary.state == CliChatState::NeedsYou
    })?;
    said.push(format!(
        "asking the person a question, it needs them: {}",
        drawn.save("needs-you.png")?.display(),
    ));
    Ok(())
}

/// The launcher pane ⌘T gives the keyboard, its Chat kind picked with Tab, and → pressed until
/// the new chat opens on `OpenCode`, in its CLI, as the host says it can once the kind reached
/// it: the window it's in.
fn launcher_on_opencode(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<AnyWindowHandle> {
    let shell = drawn.shell.clone();
    let known = drawn.cx.read(|cx| {
        let chats = shell.read(cx).shared.read(cx).chats().read(cx);
        (chats.providers().read(cx).iter()).any(|status| status.provider == OPENCODE)
    });
    said.push(format!("before ⌘T, the host had said how OpenCode stands: {known}"));
    drawn.cx.simulate_keystrokes(drawn.window, "cmd-t");
    drawn.cx.run_until_parked();
    let launcher = drawn.window;
    drawn.press(launcher, "tab")?;
    drawn.until(HOST, |drawn| {
        let runs = |cx: &gpui_kit::App| {
            let chats = shell.read(cx).shared.read(cx).chats().read(cx);
            let mut statuses = chats.providers().read(cx).iter();
            statuses.any(|status| status.provider == OPENCODE && status.cli.is_some())
        };
        Ok(drawn.cx.read(runs))
    }).map_err(|error| format!("waiting for the host to say OpenCode runs chats: {error}"))?;
    let on_opencode = |settings: &Settings| {
        settings.default_chat_provider == OPENCODE
            && settings.new_chats_run_in() == Harness::Cli
    };
    for _ in 0..harness::Harness::ALL.len() * 2 {
        if drawn.cx.read(|cx| on_opencode(settings::get(cx))) {
            break;
        }
        drawn.press(launcher, "right")?;
        drawn.cx.run_until_parked();
    }
    if !drawn.cx.read(|cx| on_opencode(settings::get(cx))) {
        return Err("→ in the launcher's Chat kind never got to OpenCode".into());
    }
    let saved = drawn.save("launcher.png")?;
    said.push(format!("→ got the launcher to OpenCode: {}", saved.display()));
    Ok(launcher)
}

/// The chat the tab shown runs in its provider's own CLI.
fn cli_chat(drawn: &mut Drawn) -> Result<CliChatPane> {
    let shell = drawn.shell.clone();
    let chat = drawn.cx.read(|cx| {
        let pane = (shell.read(cx).shared.read(cx).workspace)
            .tab_shown(Win::Main)?
            .current();
        pane.cli_chat().cloned()
    });
    chat.ok_or_else(|| "the new chat's tab isn't a chat in its CLI".into())
}

/// The view of the terminal that draws `chat`, once it's made.
fn view(drawn: &mut Drawn, chat: &CliChatPane) -> Result<Entity<TerminalView>> {
    let shell = drawn.shell.clone();
    let terminal = chat.terminal.as_ref().ok_or("the chat's terminal isn't open")?;
    (drawn
        .cx
        .read(|cx| shell.read(cx).shared.read(cx).terminals.view(terminal)))
    .ok_or_else(|| "the chat's terminal isn't drawn".into())
}

/// What the terminal that draws `chat` shows, a line per row from the top.
fn text(drawn: &mut Drawn, chat: &CliChatPane) -> Result<String> {
    let view = view(drawn, chat)?;
    Ok(drawn.cx.read(|cx| view.read(cx).text()))
}

/// Draws until what the chat's CLI reported is `done`, or says what it last reported.
fn reported(
    drawn: &mut Drawn,
    chat: &CliChatPane,
    what: &str,
    done: impl Fn(&CliChatSummary) -> bool,
) -> Result<CliChatSummary> {
    let shell = drawn.shell.clone();
    let summary = |drawn: &mut Drawn| {
        drawn.cx.read(|cx| {
            let chats = shell.read(cx).shared.read(cx).chats().read(cx);
            chats.cli_summary(&chat.chat.id).cloned()
        })
    };
    let waited = drawn.until(TURN, |drawn| Ok(summary(drawn).is_some_and(|said| done(&said))));
    let last = summary(drawn);
    waited.map_err(|error| {
        let screen = text(drawn, chat).unwrap_or_default();
        format!("waiting for {what}: {error}; it last reported {last:?}; the screen read {screen:?}")
    })?;
    last.ok_or_else(|| format!("{what}: nothing reported"))
}

/// Says `words` to the chat's CLI as a person types them, and sends them.
fn say(drawn: &mut Drawn, chat: &CliChatPane, words: &str) -> Result<()> {
    let view = view(drawn, chat)?;
    let window = drawn.window;
    (drawn.cx)
        .update_window(window, |_, window, cx| {
            window.focus(&view.focus_handle(cx), cx);
        })
        .map_err(|error| error.to_string())?;
    drawn.draw()?;
    type_line(drawn, words)
}

/// Where the chat's `OpenCode` keeps its sessions and state, afresh in the check's folder, so
/// none of the person's own come up in it, nor the model they last used, and the check's
/// sessions stay out of theirs: as `OpenCode`'s Environment setting gives them.
fn opencode_folders() -> Result<Vec<(String, String)>> {
    let root = checkout()?.join(OUT).join("opencode");
    let _ = std::fs::remove_dir_all(&root);
    ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"]
        .into_iter()
        .map(|variable| {
            let folder = root.join(variable.to_lowercase());
            std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
            Ok((variable.to_owned(), folder.to_string_lossy().into_owned()))
        })
        .collect()
}

