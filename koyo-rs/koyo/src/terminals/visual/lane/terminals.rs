//! Terminals on the other host (RA-F): opened in its project and typed in, running there in its
//! login shell; a long command kept across runs; the pane kept while the host's away and taken
//! up again once it's back; one closed from another device; a paste; and the terminal's
//! activity, read from the host. A command is typed as a person types it: only once the prompt
//! is back after the one before, and pasted into only once the pane says it runs.

use super::super::drive::text;
use super::{
    at_prompt, has_line, lines_of, open_terminal, run_line, running, screen_until, show_terminal,
    shown, start_long, terminal_of_project,
};
use crate::model::Pane;
use crate::place::Seat;
use crate::visual::lane::{Lane, Ran, Step};
use crate::visual::{Drawn, Result};

/// How many lines RA-F-09 pastes.
const PASTED: usize = 200;

/// The shown terminal's view.
fn view(lane: &Lane) -> Result<gpui_kit::Entity<koyo_term::TerminalView>> {
    let shell = lane.drawn.shell.clone();
    let shown = lane.drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        shell.shared.read(cx).shown_terminal(shell.win)
    });
    shown.ok_or_else(|| "no terminal is shown".into())
}

/// Waits until the shown terminal is back at its prompt after a command whose output ends with
/// a line that's `last`: that line with the prompt drawn under it, and the pane's status saying
/// so. The screen then.
fn back_at_prompt(lane: &mut Lane, last: impl Fn(&str) -> bool) -> Result<String> {
    screen_until(lane, "the prompt drawn after the command's output", |screen| {
        let lines = lines_of(screen);
        (lines.iter().rposition(|line| last(line))).is_some_and(|at| at + 1 < lines.len())
    })?;
    lane.until("the pane's status to say the prompt is back", |drawn| Ok(at_prompt(drawn)))?;
    text(&mut lane.drawn)
}

/// Runs `line` in the shown terminal and waits for `marker` echoed after it and the prompt
/// back: the screen.
fn answered(lane: &mut Lane, command: &str, marker: &str) -> Result<String> {
    run_line(lane, &format!("{command}; echo {marker}"))?;
    let screen = back_at_prompt(lane, |line| line == marker)?;
    lane.saw_all("screen", &lines_of(&screen));
    Ok(screen)
}

/// The lines between the command that has `marker` and `marker` echoed: what the command said.
fn said_before(screen: &str, marker: &str) -> Vec<String> {
    let lines = lines_of(screen);
    let end = lines.iter().rposition(|line| line == marker).unwrap_or(lines.len());
    let start = (lines[..end].iter())
        .rposition(|line| line.contains(&format!("echo {marker}")))
        .map_or(0, |at| at + 1);
    lines[start..end].to_vec()
}

/// RA-F-01: a terminal opened in the other host's project, `hostname` and the marker typed: the
/// host's name and the marker come back, and the tab is named by the host's shell.
pub fn opened(lane: &mut Lane, step: &Step) -> Ran {
    let (_, id) = terminal_of_project(lane)?;
    let member = lane.member()?;
    let shell = lane.drawn.shell.clone();
    let on = lane.drawn.cx.read(|cx| shell.read(cx).shared.read(cx).terminals.terminal_of(id).map(|(host, _)| host));
    lane.expect(on == Some(member), format!("the terminal on {}", lane.plan.host))?;
    let marker = step.marker();
    let screen = answered(lane, "hostname", &marker)?;
    let host = said_before(&screen, &marker).join(" ");
    let title = lane.pane_title(|pane| pane.terminal() == Some(id));
    lane.saw(format!("the tab: {title}"));
    lane.expect(!title.trim().is_empty(), "the tab named by the shell")?;
    let words = lines_of(&screen);
    lane.expect_planned(step, &words)?;
    Ok(format!("{marker} came back from {host}; the tab is named {title}"))
}

/// RA-F-02: `pwd; whoami`, which say the folder and the user on the other host.
pub fn runs_there(lane: &mut Lane, step: &Step) -> Ran {
    terminal_of_project(lane)?;
    let marker = step.marker();
    let screen = answered(lane, "pwd; whoami", &marker)?;
    let said = said_before(&screen, &marker);
    lane.expect(said.len() >= 2, "a folder and a user")?;
    lane.expect_planned(step, &said)?;
    Ok(format!("said {}", said.join(", ")))
}

/// RA-F-03: `echo $PATH`, the other host's login shell's.
pub fn login_path(lane: &mut Lane, step: &Step) -> Ran {
    terminal_of_project(lane)?;
    let marker = step.marker();
    let screen = answered(lane, "echo $PATH", &marker)?;
    let said = said_before(&screen, &marker);
    lane.expect(!said.is_empty(), "a PATH")?;
    lane.expect_planned(step, &said)?;
    Ok(format!("PATH is {}", said.join("")))
}

/// RA-F-04: a long command started with the marker, for the next run, after the app was quit,
/// to find still running.
pub fn long_command(lane: &mut Lane, step: &Step) -> Ran {
    lane.on_project()?;
    open_terminal(lane)?;
    let marker = step.marker();
    let screen = start_long(lane, &marker)?;
    lane.saw_all("screen", &lines_of(&screen));
    Ok(format!("sleep 600 running after {marker}"))
}

/// RA-F-04, in a run after the app was quit: the terminal with the marker, still running, its
/// screen as it was.
pub fn still_running(lane: &mut Lane, step: &Step) -> Ran {
    let (_, project) = lane.on_project()?;
    let marker = step.marker();
    lane.until("the project's terminals back", |drawn| {
        Ok(!drawn.panes_in(&project, Pane::terminal).is_empty())
    })?;
    let mut looked = 0;
    let mut found = None;
    lane.until(&format!("a terminal of the project showing {marker}"), |drawn| {
        let ids = drawn.panes_in(&project, Pane::terminal);
        let id = ids[looked % ids.len().max(1)];
        looked += 1;
        show_terminal(drawn, id)?;
        if text(drawn).is_ok_and(|screen| has_line(&screen, &marker)) {
            found = Some(id);
        }
        Ok(found.is_some())
    })?;
    let id = found.ok_or_else(|| format!("no terminal of the project shows {marker}"))?;
    show_terminal(&mut lane.drawn, id)?;
    lane.saw(format!("terminal {id} shows {marker}"));
    lane.until("its command running", |drawn| Ok(running(drawn)))?;
    let screen = text(&mut lane.drawn)?;
    lane.saw_all("screen", &lines_of(&screen));
    Ok(format!("the terminal with {marker} still runs, its screen intact"))
}

/// RA-F-05: with output on the screen, the other host's network taken down from outside: the
/// pane keeps its text, under "Can't reach <host>.", and nothing closes.
pub fn offline(lane: &mut Lane, step: &Step) -> Ran {
    let (project, id) = terminal_of_project(lane)?;
    let marker = step.marker();
    let screen = answered(lane, "true", &marker)?;
    lane.left.screen = Some(screen);
    let name = lane.plan.host.clone();
    let asked = format!("Take {name}'s Tailscale down, then write control/RA-F-05.go");
    lane.outside("RA-F-05", &asked)?;
    let view = view(lane)?;
    let offline = view.clone();
    lane.until("the pane to say it can't reach the host", |drawn| {
        Ok(drawn.cx.read(|cx| offline.read(cx).is_offline()))
    })?;
    let notice = lane.drawn.cx.read(|cx| view.read(cx).notice()).map(|notice| notice.to_string());
    let now = text(&mut lane.drawn)?;
    lane.saw(format!("over the terminal: {}", notice.clone().unwrap_or_default()));
    lane.saw_all("screen", &lines_of(&now));
    lane.expect(notice.as_deref() == Some(&format!("Can't reach {name}.")), format!("\"Can't reach {name}.\""))?;
    lane.expect(has_line(&now, &marker), "its text kept")?;
    let kept = lane.drawn.panes_in(&project, Pane::terminal).contains(&id);
    lane.expect(kept, "its tab still there")?;
    Ok(format!("the pane kept its text under \"Can't reach {name}.\""))
}

/// RA-F-06: the other host's network brought back from outside: the notice goes, and a new
/// command's output comes under the old text once, nothing of it repeated or lost.
pub fn reattached(lane: &mut Lane, step: &Step) -> Ran {
    let (_, _) = terminal_of_project(lane)?;
    let before = match lane.left.screen.take() {
        Some(screen) => screen,
        None => text(&mut lane.drawn)?,
    };
    let name = lane.plan.host.clone();
    let asked = format!("Bring {name}'s Tailscale back up, then write control/RA-F-06.go");
    lane.outside("RA-F-06", &asked)?;
    let back = view(lane)?;
    lane.until("the notice to go", |drawn| {
        Ok(drawn.cx.read(|cx| !back.read(cx).is_offline() && back.read(cx).notice().is_none()))
    })?;
    let marker = step.marker();
    run_line(lane, &format!("echo {marker}"))?;
    let after = back_at_prompt(lane, |line| line == marker)?;
    lane.saw_all("before", &lines_of(&before));
    lane.saw_all("after", &lines_of(&after));
    let once = lines_of(&after).iter().filter(|line| **line == marker).count();
    lane.expect(once == 1, format!("{marker} once, not {once} times"))?;
    let kept = kept_in_order(&before, &after);
    lane.expect(kept.is_ok(), kept.err().unwrap_or_default())?;
    Ok(format!("the notice went; {marker} came once under the old text"))
}

/// How many of the old screen's last lines must be there after a new command: as many as its
/// command, its output and the prompt after them can't scroll off the top.
const KEPT: usize = 8;

/// Whether what `before` showed last is in `after`, in its order, each line as many times as it
/// was, but for the prompt it ended on, which a new command repeats; why not.
fn kept_in_order(before: &str, after: &str) -> std::result::Result<(), String> {
    let mut all = lines_of(before);
    let prompt = all.pop();
    let old = &all[all.len().saturating_sub(KEPT)..];
    let new = lines_of(after);
    let mut from = 0;
    for line in old {
        let found = new[from..].iter().position(|seen| seen == line);
        from += found.ok_or_else(|| format!("\"{line}\" lost"))? + 1;
        let twice = |lines: &[String]| lines.iter().filter(|seen| *seen == line).count();
        if Some(line) != prompt.as_ref() && twice(&new) > twice(&all) {
            return Err(format!("\"{line}\" repeated"));
        }
    }
    Ok(())
}

/// The titles of the tabs of the checkout `at`: the rows the sidebar lists under it, with the
/// tabs in the sidebar, as the tab bar does with them on top.
fn tab_titles(lane: &Lane, at: &Seat) -> Vec<String> {
    let shell = lane.drawn.shell.clone();
    lane.drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let Some((project, branch)) = workspace.unit_at(at) else {
            return Vec::new();
        };
        (workspace.projects[project].branches.get(branch).into_iter())
            .flat_map(|unit| unit.tabs().iter().map(|tab| tab.first().title.to_string()))
            .collect()
    })
}

/// RA-F-07: a terminal of the other host's project, typed in, closed from another device: its
/// tab closes in the window by itself, and the sidebar no longer lists it under the checkout.
pub fn closed_elsewhere(lane: &mut Lane, step: &Step) -> Ran {
    let (_, project) = lane.on_project()?;
    let id = open_terminal(lane)?;
    let marker = step.marker();
    answered(lane, "true", &marker)?;
    let shell = lane.drawn.shell.clone();
    let handle = |drawn: &Drawn| drawn.cx.read(|cx| shell.read(cx).shared.read(cx).terminals.handle_of(id).cloned());
    lane.until("the terminal's handle known", |drawn| Ok(handle(drawn).is_some()))?;
    let handle = handle(&lane.drawn).ok_or("the terminal has no handle")?;
    let title = lane.pane_title(|pane| pane.terminal() == Some(id));
    lane.saw_all("the checkout's tabs before", &tab_titles(lane, &project));
    let name = lane.plan.host.clone();
    let asked = format!(
        "Close the terminal \"{title}\" ({handle}) on {name} from another device, then write \
         control/RA-F-07.go"
    );
    let said = lane.outside("RA-F-07", &asked)?;
    lane.saw(format!("outside said: {said}"));
    let gone = |drawn: &Drawn| {
        drawn.cx.read(|cx| shell.read(cx).shared.read(cx).workspace.find_pane(|pane| pane.terminal() == Some(id)).is_none())
    };
    lane.until("its tab to close by itself", |drawn| Ok(gone(drawn)))?;
    lane.drawn.draw()?;
    let after = tab_titles(lane, &project);
    lane.saw_all("the checkout's tabs after", &after);
    let listed = lane.drawn.panes_in(&project, Pane::terminal).contains(&id);
    lane.expect(!listed, "the sidebar no longer lists it")?;
    Ok(format!(
        "the tab of {handle}, \"{title}\", closed by itself and the sidebar no longer lists it; \
         outside: {said}"
    ))
}

/// RA-F-09: 200 lines pasted into `cat` writing a file on the other host, as a paste brings them
/// (the clipboard left alone), as a person pastes: once the pane says `cat` runs, its input
/// ended with ctrl-d once the paste, which ends its last line, is on the screen, and the file
/// counted once the prompt is back: the file has exactly those lines.
pub fn pasted(lane: &mut Lane, step: &Step) -> Ran {
    terminal_of_project(lane)?;
    let marker = step.marker();
    let file = format!("/tmp/{marker}.txt");
    run_line(lane, &format!("cat > {file}"))?;
    lane.until("the pane's status to say cat runs", |drawn| Ok(running(drawn)))?;
    let lines: Vec<String> = (1..=PASTED).map(|line| format!("{marker}-{line:03}")).collect();
    let pasting = lines.join("\n") + "\n";
    let view = view(lane)?;
    lane.drawn.cx.update(|cx| view.update(cx, |view, _| view.paste_text(pasting)));
    lane.saw(format!("pasted {PASTED} lines, {} to {}", lines[0], lines[PASTED - 1]));
    let last = &lines[PASTED - 1];
    screen_until(lane, "the paste's last line on the screen", |screen| has_line(screen, last))?;
    let window = lane.drawn.window;
    lane.press_in(window, "ctrl-d")?;
    lane.saw("pressed: ctrl-d");
    lane.until("the prompt back once cat ended", |drawn| Ok(at_prompt(drawn)))?;
    let check = format!(
        "echo \"lines=$(wc -l < {file} | tr -d ' ') unique=$(sort -u {file} | wc -l | tr -d ' ') \
         first=$(head -1 {file}) last=$(tail -1 {file})\""
    );
    let wanted = format!("lines={PASTED} unique={PASTED} first={} last={}", lines[0], lines[PASTED - 1]);
    run_line(lane, &check)?;
    let screen = back_at_prompt(lane, |line| line.starts_with("lines="))?;
    lane.saw_all("screen", &lines_of(&screen));
    lane.expect(has_line(&screen, &wanted), format!("\"{wanted}\""))?;
    Ok(format!("{file} on the host has the {PASTED} lines, once each"))
}

/// RA-F-10: the terminal's Activity, ⌘⇧L: its commands and output, read from the other host.
pub fn activity(lane: &mut Lane, step: &Step) -> Ran {
    let (_, id) = terminal_of_project(lane)?;
    let marker = step.marker();
    let typed = format!("echo {marker}");
    run_line(lane, &typed)?;
    screen_until(lane, "the marker", |screen| has_line(screen, &marker))?;
    let window = lane.drawn.window;
    lane.press_in(window, "cmd-shift-l")?;
    let shell = lane.drawn.shell.clone();
    let panel = |drawn: &Drawn| drawn.cx.read(|cx| shell.read(cx).shared.read(cx).terminals.panels.get(&id).cloned());
    lane.until("the Activity panel to list the command", |drawn| {
        Ok(panel(drawn).is_some_and(|panel| {
            drawn.cx.read(|cx| (panel.read(cx).commands().iter()).any(|(command, _)| command.contains(&typed)))
        }))
    })?;
    let panel = panel(&lane.drawn).ok_or("the Activity panel closed")?;
    let (commands, actions) = lane.drawn.cx.read(|cx| {
        let panel = panel.read(cx);
        let commands: Vec<String> = (panel.commands().into_iter())
            .map(|(command, exit)| format!("{command}  (exit {})", exit.map_or("-".to_owned(), |code| code.to_string())))
            .collect();
        (commands, panel.actions())
    });
    lane.saw_all("Activity, its commands", &commands);
    lane.saw_all("Activity, what happened", &actions);
    let _ = shown(lane);
    Ok(format!("Activity lists {} commands, {typed} among them", commands.len()))
}
