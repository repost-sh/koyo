//! A terminal tab drawn as the app draws it, on a shell the daemon runs in a scratch
//! repository, saved as PNGs in `.artifacts/qa/terminal/`: the prompt, a command and its
//! output, history and Ctrl-C, text through the input method, the status and control bar as
//! an agent holds the terminal and the person takes it, colours and box drawing, a
//! selection by mouse, the history scrolled back, a full-screen program, the tab resized as the
//! sidebar folds away or opens beside it, and the tab closed with ⌘W and opened again with ⌘⇧T, then brought back
//! from the daemon as the app does when it starts, after the daemon restarted, and from
//! under a daemon of another build. It says how long the prompt and a long output took to
//! show.
//!
//! The daemon, its shell and what they write stay in the checkout: the shell's home is a
//! scratch folder, and the daemon's folder is in the checkout too. The check starts the daemon
//! afresh in it, so no earlier run's terminals come back.
//!
//! ```sh
//! mkdir -p .artifacts/t/home .artifacts/t/tmp && touch .artifacts/t/home/.zshrc &&
//!   SHELL=/bin/zsh HOME=$PWD/.artifacts/t/home TMPDIR=$PWD/.artifacts/t/tmp \
//!   KOYO_DATA_DIR=$PWD/.artifacts/t KOYO_CONFIG_DIR=$PWD/.artifacts/qa/terminal/config \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-terminal
//! ```

mod control;
mod delete;
mod drive;
pub mod hosts;
pub mod lane;
mod links;
pub mod look;
pub mod opencode;
pub mod themes;
mod panel;
mod paste;
mod stop;
mod older;
mod upgrade;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::App;
use koyo_term::{OwnTerminals, ScrollPageUp, ScrollToBottom};
use koyo_gateway_control::GatewayDir;
use koyo_term_control::{ClientKind, DaemonCommand, Hello, OwnDaemon, TermDir};
use koyo_workspace_control::{OwnWorkspace, Session, WorkspaceDir};

use crate::hosts::Hosts;
use crate::place::{HostId, Seat};
use crate::projects::WorktreeRead;
use crate::settings;
use crate::shell::{NewTerminal, Shared, ToggleSidebar};
use crate::test_support::try_git;
use crate::visual::{Drawn, Result, checkout};
use drive::{
    act, alt_screen, cell, click, drag, focused, folded, in_focus, press, selected, terminal,
    text, type_keys, type_line, wait, wait_until, wheel,
};

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/terminal";
/// Colours, styles and box drawing, pasted as one command.
const COLOURS: &str = "printf '\\e[1;31mbold red\\e[0m \\e[3;32mitalic green\\e[0m \\e[4;34munderline blue\\e[0m \\e[7m inverse \\e[0m \\e[48;5;214m\\e[30m 256 \\e[0m \\e[38;2;120;80;220mtruecolor\\e[0m\\n┌──┬──┐ ━━┳━━ ▀▄█▌▐░▒▓ 字 🙂\\n│ab│cd│   ┃   ╭─╮ ═══\\n└──┴──┘ ━━┻━━ ╰─╯ box-done\\n'";

pub fn run() -> ExitCode {
    crate::visual::run(draw)
}

fn draw() -> Result<Vec<String>> {
    crate::sight::count_unseen(true);
    let term = own_daemon()?;
    let repo = scratch_repository(OUT, "A scratch repository for the terminal check.\n")?;
    let mut drawn = Drawn::open_in(OUT)?;
    serve_here(&mut drawn, &repo, &TermDir::at(term.clone()).socket())?;
    let listed = listed_here(&mut drawn, &repo)?;
    select_repository(&mut drawn, &repo, listed)?;
    let mut said = Vec::new();
    let found = run_shell(&mut drawn, &mut said);
    stop_own_daemon(&mut drawn, term, &mut said);
    stop_own_gateway(drawn, &mut said);
    found.map(|()| said)
}

/// The folder of the check's own terminal daemon, emptied so no earlier run's terminals come
/// back: in the data folder `KOYO_DATA_DIR` names, which has to be in the checkout, so the
/// check's daemon stays out of the app's.
fn own_daemon() -> Result<PathBuf> {
    let data = std::env::var_os("KOYO_DATA_DIR")
        .map(PathBuf::from)
        .ok_or("set KOYO_DATA_DIR, so the check's daemon stays out of the app's")?;
    if !data.starts_with(checkout()?) {
        return Err("KOYO_DATA_DIR must be a folder in this checkout".into());
    }
    let term = data.join("term");
    let _ = std::fs::remove_dir_all(&term);
    Ok(term)
}

/// Stops the check's own daemon, in `term`, and waits until it's gone.
fn stop_own_daemon(drawn: &mut Drawn, term: PathBuf, said: &mut Vec<String>) {
    let shell = drawn.shell.clone();
    let own = drawn
        .cx
        .update(|cx| shell.read(cx).shared.read(cx).own_terminals(cx));
    let own = own.unwrap_or_else(|| {
        let daemon = OwnDaemon::new(TermDir::at(term.clone()), DaemonCommand::binary("koyo"));
        OwnTerminals::new(daemon, "0")
    });
    if let Err(error) = own.shutdown() {
        said.push(format!("couldn't stop the check's daemon: {error}"));
    }
    let socket = TermDir::at(term).socket();
    if let Err(error) = drawn.until(Duration::from_secs(10), |_| Ok(!socket.exists())) {
        said.push(format!("the check's daemon didn't stop: {error}"));
    }
}

/// Stops the gateway the check's app started in its data folder as it followed the pool
/// (`gateway_feed`), which an app that quits leaves running: the app quits first, so none of its
/// followers starts the gateway again.
fn stop_own_gateway(mut drawn: Drawn, said: &mut Vec<String>) {
    drawn.cx.update(App::shutdown);
    drop(drawn);
    let data = settings::data_dir();
    let Some(gateway) = data.and_then(|data| crate::pool_records::own_gateway(&data)) else {
        return;
    };
    if let Err(error) = stop_gateway(gateway.dir()) {
        said.push(format!("the check's gateway didn't stop: {error}"));
    }
}

/// Has this machine's workspace service be one served in this process over a store in the
/// check's folder, listing `repo` and asking the terminal daemon at `terminals`, and reaching no
/// chats.
fn serve_here(drawn: &mut Drawn, repo: &Path, terminals: &Path) -> Result<()> {
    let dir = WorkspaceDir::at(checkout()?.join(OUT).join("workspace"));
    let _ = std::fs::remove_dir_all(dir.root());
    let release = env!("CARGO_PKG_VERSION");
    let gateway = GatewayDir::at(dir.root().join("gateway"));
    let never_run = koyo_workspaced::Own {
        program: "/nonexistent/koyo-workspaced".into(),
        words: Vec::new(),
    };
    let elsewhere = (terminals.to_owned(), dir.root().join("a.sock"), gateway);
    let connect = koyo_workspaced::in_process(&dir, elsewhere, never_run, release)
        .map_err(|error| format!("the check's workspace service didn't start: {error}"))?;
    let session = Session::over(connect, release);
    let client = session.client().map_err(|error| error.to_string())?;
    client.add_project(repo).map_err(|error| error.to_string())?;
    let facts = client.facts().map_err(|error| error.to_string())?;
    let own = OwnWorkspace::new(dir, || Command::new("/nonexistent/koyo-workspaced"));
    drawn.cx.update(|cx| {
        crate::workspace_service::told_facts(HostId::This, facts, cx);
        cx.global_mut::<Hosts>().use_own_workspace(Some((own, Arc::new(session))));
    });
    Ok(())
}

/// `repo`'s worktrees as this machine's workspace service lists them now, each by its id there.
fn listed_here(drawn: &mut Drawn, repo: &Path) -> Result<WorktreeRead> {
    let session = drawn.cx.read(|cx| Hosts::global(cx).this().workspace().cloned());
    let session = session.ok_or("this machine has no workspace service")?;
    let client = session.client().map_err(|error| error.to_string())?;
    Ok(WorktreeRead::of(WorktreeRead::number(), client.worktrees(repo)))
}

/// `repo` listed in the window as `listed` says, and selected.
fn select_repository(drawn: &mut Drawn, repo: &Path, listed: WorktreeRead) -> Result<()> {
    let shell = drawn.shell.clone();
    let selected = drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                shared.show_worktrees(repo, listed, cx);
                shared.save_projects(cx);
                shared.workspace.select_at(by, &Seat::here(repo))
            })
        })
    });
    if selected { Ok(()) } else { Err("the scratch repository wasn't listed".into()) }
}

fn run_shell(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let started = Instant::now();
    act(drawn, Box::new(NewTerminal))?;
    wait(drawn, "the prompt", |text| !text.trim().is_empty())?;
    said.push(format!(
        "the prompt was drawn {} ms after New Terminal",
        started.elapsed().as_millis()
    ));
    let had = focused(drawn)?;
    said.push(format!(
        "the new terminal had the keyboard on its own: {had}"
    ));
    in_focus(drawn)?;

    type_line(drawn, "echo hello-koyo")?;
    wait(drawn, "echo's output", |text| {
        text.matches("hello-koyo").count() >= 2
    })?;
    said.push(format!("{}", drawn.save("shell.png")?.display()));
    keys(drawn)?;
    paste::paste(drawn, said)?;
    control::control(drawn, said)?;
    panel::panel(drawn, said)?;
    stop::stop(drawn, said)?;
    delete::delete(drawn, said)?;

    let view = terminal(drawn)?;
    (drawn.cx).update(|cx| view.update(cx, |view, _| view.paste_text(COLOURS.into())));
    drop(view);
    press(drawn, "enter")?;
    wait(drawn, "the colours pasted", |text| {
        text.lines().any(|line| line.ends_with("box-done"))
    })?;
    said.push(format!("{}", drawn.save("colours.png")?.display()));

    let code_font = |drawn: &mut Drawn, family: Option<&str>| {
        let family = family.map(str::to_owned);
        (drawn.cx).update(|cx| settings::update(cx, |settings| settings.fonts.code = family));
    };
    code_font(drawn, Some("Menlo"));
    said.push(format!("{}", drawn.save("colours-menlo.png")?.display()));
    code_font(drawn, None);

    selection(drawn, said)?;
    links::links(drawn, said)?;
    scrollback(drawn, said)?;
    full_screen(drawn, said)?;
    resized(drawn, said)?;
    reattached(drawn, said)?;
    after_restart(drawn, said)?;
    upgrade::other_build(drawn, said)?;
    stop::end_everything(drawn, said)
}

/// The shell's history and Ctrl-C, and text the input method delivers.
fn keys(drawn: &mut Drawn) -> Result<()> {
    press(drawn, "up")?;
    press(drawn, "enter")?;
    wait(drawn, "the command again from history", |text| {
        text.matches("hello-koyo").count() >= 4
    })?;
    type_line(drawn, "sleep 30")?;
    wait(drawn, "sleep to start", |text| {
        text.ends_with("sleep 30") || text.ends_with("sleep 30\n")
    })?;
    let started = Instant::now();
    wait_until(drawn, "a moment", |_| {
        Ok(started.elapsed() >= Duration::from_millis(300))
    })?;
    press(drawn, "ctrl-c")?;
    type_line(drawn, "echo interrupted")?;
    wait(drawn, "a command after Ctrl-C", |text| {
        text.lines().any(|line| line == "interrupted")
    })?;
    type_line(drawn, "echo café-ü")?;
    wait(drawn, "accented text", |text| {
        text.lines().any(|line| line == "café-ü")
    })?;
    program_keys(drawn)
}

/// Keys the app would take if the terminal didn't keep them: Tab reaches the shell, which
/// completes the command, ⌘⌫ deletes the line, and ⌥← and ⌥→ go a word back and on, as
/// `MAC_EDITING` has them.
fn program_keys(drawn: &mut Drawn) -> Result<()> {
    type_keys(drawn, "whoam")?;
    wait(drawn, "the start of a command", |text| {
        text.trim_end().ends_with("whoam")
    })?;
    press(drawn, "tab")?;
    wait(drawn, "Tab's completion", |text| {
        text.trim_end().ends_with("whoami")
    })?;
    press(drawn, "cmd-backspace")?;
    wait(drawn, "⌘⌫ to delete the line", |text| {
        !text.trim_end().ends_with("whoami")
    })?;
    type_line(drawn, "echo keys-reached")?;
    wait(drawn, "a command on the emptied line", |text| {
        text.lines().any(|line| line == "keys-reached")
    })?;
    type_keys(drawn, "echo one two")?;
    press(drawn, "alt-left")?;
    type_keys(drawn, "X")?;
    press(drawn, "alt-right")?;
    type_keys(drawn, "Y")?;
    press(drawn, "enter")?;
    wait(drawn, "⌥← and ⌥→ to move a word", |text| {
        text.lines().any(|line| line == "one XtwoY")
    })
}

/// A word chosen by a double click and a run of cells by a drag, read back as Copy reads
/// them.
fn selection(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let row = (text(drawn)?.lines()).position(|line| line == "interrupted");
    let row = u16::try_from(row.ok_or("the word to select isn't on screen")?)
        .map_err(|error| error.to_string())?;
    let word = cell(drawn, 3, row)?;
    click(drawn, word, 2)?;
    let double = selected(drawn)?;
    if double.as_deref() != Some("interrupted") {
        return Err(format!("a double click selected {double:?}, not the word"));
    }
    let (from, to) = (cell(drawn, 0, row)?, cell(drawn, 4, row)?);
    drag(drawn, from, to)?;
    let dragged = selected(drawn)?;
    if dragged.as_deref() != Some("inter") {
        return Err(format!("dragging over five cells selected {dragged:?}"));
    }
    said.push(format!("{}", drawn.save("selection.png")?.display()));
    Ok(())
}

/// A long output, how long it took to show, and its history paged and wheeled back.
fn scrollback(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let started = Instant::now();
    type_line(drawn, "seq 1 100000")?;
    wait(drawn, "seq's last line", |text| {
        text.lines().any(|line| line == "100000")
    })?;
    said.push(format!(
        "seq 1 100000 was drawn to its end {} ms after Enter",
        started.elapsed().as_millis()
    ));
    act(drawn, Box::new(ScrollPageUp))?;
    wait(drawn, "a page of history", |text| {
        !text.contains("100000") && text.lines().any(|line| line == "99950")
    })?;
    said.push(format!("{}", drawn.save("scrolled.png")?.display()));
    act(drawn, Box::new(ScrollToBottom))?;
    wait(drawn, "the bottom again", |text| {
        text.lines().any(|line| line == "100000")
    })?;
    let at = cell(drawn, 10, 10)?;
    wheel(drawn, at, 5.)?;
    wait(drawn, "the wheel's history", |text| {
        !text.contains("100000") && text.lines().any(|line| line == "99995")
    })?;
    act(drawn, Box::new(ScrollToBottom))?;
    wait(drawn, "the bottom after the wheel", |text| {
        text.contains("100000")
    })
}

/// A program on the alternate screen, and the shell's screen back after it.
fn full_screen(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    type_line(drawn, "vi -u NONE README.md")?;
    wait_until(drawn, "vi", |drawn| {
        Ok(alt_screen(drawn)? && text(drawn)?.contains("scratch"))
    })?;
    said.push(format!("{}", drawn.save("vi.png")?.display()));
    type_line(drawn, ":q!")?;
    wait_until(drawn, "vi quitting", |drawn| Ok(!alt_screen(drawn)?))?;
    said.push(format!("{}", drawn.save("after-vi.png")?.display()));
    Ok(())
}

/// The tab resized by the sidebar folding away or opening beside it, as its shell reads it.
fn resized(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let view = terminal(drawn)?;
    let size = |drawn: &mut Drawn| drawn.cx.read(|cx| view.read(cx).grid_size());
    let Some((cols_before, _)) = size(drawn) else {
        return Err("the tab's terminal isn't laid out".into());
    };
    act(drawn, Box::new(ToggleSidebar))?;
    folded(drawn)?;
    let (cols, rows) = size(drawn).ok_or("the tab's terminal isn't laid out")?;
    if cols == cols_before {
        return Err(format!("the tab stayed {cols} columns as the sidebar folded"));
    }
    focused(drawn)?;
    type_line(drawn, "stty size")?;
    let expected = format!("{rows} {cols}");
    wait(drawn, "the shell's size", |text| {
        text.lines().any(|line| line == expected)
    })?;
    said.push(format!(
        "the sidebar toggled took the tab from {cols_before} columns to {cols}, as its shell reads"
    ));
    said.push(format!("{}", drawn.save("resized.png")?.display()));
    Ok(())
}

/// The tab gone as quitting the app takes it, which leaves the terminal running in the daemon,
/// and brought back from the daemon as the app does when it starts, its screen as it was.
fn reattached(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let as_it_was = |text: &str| text.replace('\n', "").contains("% stty size");
    let closed = terminal(drawn)?.downgrade();
    let shell = drawn.shell.clone();
    (drawn.cx).update(|cx| {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            (shell.shared).update(cx, |shared, cx| shared.let_go_of_shown_terminal(by, cx));
        });
    });
    wait_until(drawn, "the tab to go", |drawn| Ok(terminal(drawn).is_err()))?;
    wait_until(drawn, "its view to go", |_| Ok(closed.upgrade().is_none()))?;
    (drawn.cx).update(|cx| {
        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, Shared::restore_terminals_again);
        });
    });
    wait(drawn, "the terminal back from the daemon", as_it_was)?;
    said.push(format!("{}", drawn.save("restored.png")?.display()));
    Ok(())
}

/// The daemon stopped under the app, as a reboot stops it, and the terminals brought back as
/// the app does when it starts: the person's shell runs again from the screen it had.
fn after_restart(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    const RESTORED: &str = "[restored after the terminal daemon restarted]";
    let shell = drawn.shell.clone();
    let closed = terminal(drawn)?.downgrade();
    (drawn.cx).update(|cx| {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            (shell.shared).update(cx, |shared, cx| shared.let_go_of_shown_terminal(by, cx));
        });
    });
    wait_until(drawn, "the tab to go", |drawn| Ok(terminal(drawn).is_err()))?;
    wait_until(drawn, "its view to go", |_| Ok(closed.upgrade().is_none()))?;
    let own = drawn
        .cx
        .update(|cx| shell.read(cx).shared.read(cx).own_terminals(cx));
    let dir = own
        .ok_or("the app has no terminal client")?
        .daemon()
        .dir()
        .clone();
    stop_daemon(&dir)?;
    wait_until(drawn, "the daemon to stop", |_| Ok(!dir.socket().exists()))?;
    (drawn.cx).update(|cx| {
        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, Shared::restore_terminals_again);
        });
    });
    wait(drawn, "the shell run again from its screen", |text| {
        let text = text.replace('\n', "");
        let (before, after) = text.split_once(RESTORED).unwrap_or_default();
        before.contains("% stty size") && after.contains('%')
    })?;
    control::holds(drawn, "the shell run again to be at its prompt", |state| {
        state.status == koyo_term_control::Status::Idle && state.reason == "prompt"
    })?;
    said.push(format!("{}", drawn.save("after-restart.png")?.display()));
    said.push("after the daemon restarted, the shell ran again from the screen it had".into());
    Ok(())
}

/// Stops the daemon as the command line does; the app's own client wouldn't start it again.
fn stop_daemon(dir: &TermDir) -> Result<()> {
    let hello = Hello::new(ClientKind::Cli, "visual-check", "0");
    OwnDaemon::end(dir, &hello).map_err(|error| format!("the daemon didn't stop: {error}"))
}

/// Stops the gateway in `dir` as the command line does, and returns once nothing listens on its
/// socket.
fn stop_gateway(dir: &GatewayDir) -> std::io::Result<()> {
    koyo_gateway_control::own::stop(dir)
}

/// A repository of one commit under a check's folder, `out`, made afresh, with `readme` as its
/// README.
fn scratch_repository(out: &str, readme: &str) -> Result<PathBuf> {
    repository_at(&checkout()?.join(out).join("repo"), readme)
}

/// A repository of one commit at `root`, made afresh, with `readme` as its README.
fn repository_at(root: &Path, readme: &str) -> Result<PathBuf> {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).map_err(|error| error.to_string())?;
    std::fs::write(root.join("README.md"), readme).map_err(|error| error.to_string())?;
    try_git(root, &["init", "-q", "-b", "main"])?;
    try_git(root, &["add", "."])?;
    try_git(root, &["commit", "-q", "-m", "scratch"])?;
    root.canonicalize().map_err(|error| error.to_string())
}
