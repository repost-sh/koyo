//! The lane check's steps in the sidebar (RA-E) and in the other host's terminals (RA-F)
//! (`visual::lane`), and what they share: a terminal opened, shown and typed in as a person does.

use koyo_term_control::Status;

use super::control::state;
use super::drive::{act, focused, text, type_line};
use crate::model::TermRef;
use crate::place::Seat;
use crate::shell::NewTerminal;
use crate::visual::{Drawn, Result};
use crate::visual::lane::{Lane, Ran, Step};

mod away;
mod projects;
mod terminals;
mod worktrees;

/// The step `id` takes, if it's one of the sidebar's or the terminals'.
pub fn steps(id: &str) -> Option<fn(&mut Lane, &Step) -> Ran> {
    Some(match id {
        "RA-E-01" => projects::joined,
        "RA-E-02" => projects::alone,
        "RA-E-05" => worktrees::made,
        "RA-E-06" => worktrees::deleted,
        "RA-E-07" => away::offline,
        "RA-E-08" => away::back,
        "RA-E-09" => away::came_back,
        "RA-F-01" => terminals::opened,
        "RA-F-02" => terminals::runs_there,
        "RA-F-03" => terminals::login_path,
        "RA-F-04" => terminals::long_command,
        "RA-F-04-back" => terminals::still_running,
        "RA-F-05" => terminals::offline,
        "RA-F-06" => terminals::reattached,
        "RA-F-07" => terminals::closed_elsewhere,
        "RA-F-09" => terminals::pasted,
        "RA-F-10" => terminals::activity,
        _ => return None,
    })
}

/// The terminal tab shown.
fn shown(lane: &Lane) -> Option<TermRef> {
    let shell = lane.drawn.shell.clone();
    lane.drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        Some(shell.shared.read(cx).shown(shell.win)?.0)
    })
}

/// Opens a terminal in the checkout selected, as File → New Terminal does: the terminal once
/// it's at its prompt.
pub(crate) fn open_terminal(lane: &mut Lane) -> Result<TermRef> {
    act(&mut lane.drawn, Box::new(NewTerminal))?;
    lane.until("the new terminal at its prompt", |drawn| {
        Ok(at_prompt(drawn) && text(drawn).is_ok_and(|text| !text.trim().is_empty()))
    })?;
    shown(lane).ok_or_else(|| "no terminal is shown".into())
}

/// Whether the shown terminal's pane says its shell is at its prompt: its status, from the
/// shell's marks, as its header shows it.
fn at_prompt(drawn: &mut Drawn) -> bool {
    state(drawn).is_some_and(|state| state.status.idle())
}

/// Whether the terminal shown runs a command.
pub(crate) fn running(drawn: &mut Drawn) -> bool {
    state(drawn).is_some_and(|state| state.status == Status::Running)
}

/// Shows `terminal` in `drawn`, as a click on its row in its group or its tab does, and draws.
fn show_terminal(drawn: &mut Drawn, terminal: &TermRef) -> Result<()> {
    if !drawn.show_terminal(terminal) {
        return Err(format!("terminal {} has no tab", terminal.handle));
    }
    drawn.draw()
}

/// A terminal of the checkout `at` at its prompt, shown: the one shown if it's that, else the
/// first of its others that is, else one opened now, as one still running a command is left to it.
fn terminal_in(lane: &mut Lane, at: &Seat) -> Result<TermRef> {
    let shell = lane.drawn.shell.clone();
    let idle = |lane: &Lane, terminal: &TermRef| {
        lane.drawn.cx.read(|cx| {
            let state = shell.read(cx).shared.read(cx).terminals.state_of(terminal).cloned();
            state.is_some_and(|state| state.status.idle())
        })
    };
    let theirs: Vec<TermRef> = (lane.drawn.terminals_in(at).into_iter())
        .filter(|terminal| idle(lane, terminal))
        .collect();
    match (shown(lane), theirs.first()) {
        (Some(terminal), _) if theirs.contains(&terminal) => Ok(terminal),
        (_, Some(terminal)) => {
            let terminal = terminal.clone();
            show_terminal(&mut lane.drawn, &terminal)?;
            Ok(terminal)
        }
        (_, None) => open_terminal(lane),
    }
}

/// The other host's project, its main checkout selected, and a terminal of it shown.
fn terminal_of_project(lane: &mut Lane) -> Result<(Seat, TermRef)> {
    let (_, project) = lane.on_project()?;
    let terminal = terminal_in(lane, &project)?;
    Ok((project, terminal))
}

/// Types `line` in the terminal shown and presses Enter, as a person does.
pub(crate) fn run_line(lane: &mut Lane, typed: &str) -> Result<()> {
    focused(&mut lane.drawn)?;
    type_line(&mut lane.drawn, typed)?;
    lane.saw(format!("typed: {typed}"));
    Ok(())
}

/// Draws until the shown terminal's screen is `done`: the screen then.
pub(crate) fn screen_until(lane: &mut Lane, what: &str, done: impl Fn(&str) -> bool) -> Result<String> {
    lane.until(what, |drawn| Ok(text(drawn).is_ok_and(|screen| done(&screen))))?;
    text(&mut lane.drawn)
}

/// Runs `echo <marker>; sleep 600` in the terminal shown, a command that runs on, and waits for
/// the marker and the pane saying it runs: the screen with the marker.
pub(crate) fn start_long(lane: &mut Lane, marker: &str) -> Result<String> {
    run_line(lane, &format!("echo {marker}; sleep 600"))?;
    let screen = screen_until(lane, "the marker", |screen| has_line(screen, marker))?;
    lane.until("the command running", |drawn| Ok(running(drawn)))?;
    Ok(screen)
}

/// Whether `screen` has a line that's `line`, but for the spaces after it.
pub(crate) fn has_line(screen: &str, line: &str) -> bool {
    screen.lines().any(|seen| seen.trim_end() == line)
}

/// The lines of `screen` that have something on them.
fn lines_of(screen: &str) -> Vec<String> {
    (screen.lines())
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}
