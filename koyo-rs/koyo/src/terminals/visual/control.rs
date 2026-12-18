//! The terminal's state as the person sees it: the status following the shell's marks, an agent
//! holding the terminal, the person's typing refused while it does, Take control making it the
//! person's, the agent refused from then on, and Stop, which gives it back; a terminal the agent
//! opens appearing as a tab without taking the focus, and going with its tab when the agent
//! closes it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_term::TermClient;
use koyo_term_control::client::{Attachment, Frame};
use koyo_term_control::{
    AttachOptions, ClientKind, Connection, ErrorCode, Handle, Hello, LogKind, Naming, OpenRequest,
    Place, Program, Selector, Status,
};

use super::drive::{type_line, wait, wait_until};
use crate::place::HostId;
use crate::terminals::states::State;
use crate::visual::{Drawn, Result};

/// What the app knows of the shown terminal.
pub(super) fn state(drawn: &mut Drawn) -> Option<State> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let shared = shell.shared.read(cx);
        let id = shared.shown(shell.win)?.0;
        shared.terminals.state_of(id).cloned()
    })
}

pub(super) fn holds(drawn: &mut Drawn, what: &str, test: impl Fn(&State) -> bool) -> Result<()> {
    wait_until(drawn, what, |drawn| {
        Ok(state(drawn).is_some_and(|state| test(&state)))
    })
}

pub fn control(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    type_line(drawn, "sleep 1")?;
    holds(drawn, "the status to say a command runs", |state| {
        state.status == Status::Running && state.reason == "command running"
    })?;
    holds(drawn, "the status to say the prompt is back", |state| {
        state.status == Status::Idle && state.reason == "prompt"
    })?;
    said.push("the status followed the shell: a command running, then the prompt".into());

    let shell = drawn.shell.clone();
    let found = drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let id = shell.shared.read(cx).shown(shell.win)?.0;
        Some((
            shell.shared.read(cx).own_terminals(cx)?,
            shell.shared.read(cx).terminals.handle_of(id)?.clone(),
        ))
    });
    let (own, handle) = found.ok_or("the shown terminal isn't known yet")?;
    let agent = connect_agent(own.daemon().dir())?;
    let dir = own.daemon().dir().clone();
    let client = own.client;
    let attached = attach_and_claim(&agent, &handle)?;
    holds(drawn, "the bar to show the agent", |state| {
        state
            .agent()
            .is_some_and(|agent| agent.label == "visual-agent")
    })?;
    said.push(format!("{}", drawn.save("agent.png")?.display()));

    person_takes_control(drawn, (&client, &dir), &attached, &handle, said)?;

    (client.connection_now())
        .and_then(|session| session.release(&handle))
        .map_err(|error| format!("giving back: {error}"))?;
    holds(drawn, "the terminal to be no one's", |state| {
        state.control.holder.is_none()
    })?;
    said.push(format!("{}", drawn.save("given-back.png")?.display()));
    agent_opens(drawn, &agent, &handle, said)?;
    agent.close();

    type_line(drawn, "printf '\\e]9;the check needs you\\a'")?;
    holds(drawn, "the terminal to need the person", |state| {
        state.status == Status::NeedsInput && state.reason.starts_with("notification")
    })?;
    let counted = drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let shared = shell.shared.read(cx);
        let branch = (shared.workspace)
            .branch(shell.win)
            .map(crate::model::BranchUnit::seat);
        branch.map_or(0, |at| shared.terminals_needing_input(&at))
    });
    if counted != 1 {
        return Err(format!(
            "the branch counts {counted} terminals needing the person, not 1"
        ));
    }
    said.push(format!("{}", drawn.save("needs-input.png")?.display()));
    type_line(drawn, "true")?;
    holds(drawn, "typing to answer it", |state| {
        state.status != Status::NeedsInput
    })?;
    said.push("a notification made the terminal need the person, and typing answered it".into());
    Ok(())
}

/// The person's typing while the agent holds the terminal is refused and takes nothing; Take
/// control, which the pill's button asks for, makes the terminal theirs, and the agent is
/// refused from then on.
fn person_takes_control(
    drawn: &mut Drawn,
    (client, dir): (&TermClient, &koyo_term_control::TermDir),
    attached: &Attachment,
    handle: &Handle,
    said: &mut Vec<String>,
) -> Result<()> {
    type_line(drawn, "echo mine")?;
    let activity = dir.journal(handle, LogKind::Activity);
    wait_until(drawn, "the daemon to refuse the person's typing", |_| {
        Ok(std::fs::read_to_string(&activity)
            .is_ok_and(|logged| logged.contains("tried to write: pressed enter")))
    })?;
    said.push("the person's typing was refused while the agent held the terminal".into());

    (client.connection_now())
        .and_then(|session| session.claim(handle, false, None))
        .map_err(|error| format!("taking control: {error}"))?;
    holds(drawn, "the terminal to be the person's", State::yours)?;
    type_line(drawn, "echo yours")?;
    wait(drawn, "the person's command", |text| {
        text.lines().any(|line| line == "yours")
    })?;
    said.push(format!("{}", drawn.save("taken.png")?.display()));
    match refused(attached) {
        Some(ErrorCode::PersonHasControl) => {
            said.push("the agent's write was refused: person_has_control".into());
            Ok(())
        }
        other => Err(format!(
            "the agent's write after Take control got {other:?}"
        )),
    }
}

/// The agent opens a terminal in the branch: it gets a tab, the person's terminal still
/// shown; the agent closes it, and the tab goes.
fn agent_opens(
    drawn: &mut Drawn,
    agent: &Connection,
    persons: &Handle,
    said: &mut Vec<String>,
) -> Result<()> {
    let shell = drawn.shell.clone();
    let branch: Option<PathBuf> = drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        (shell.shared.read(cx).workspace)
            .branch(shell.win)
            .map(|unit| unit.worktree.path.clone())
    });
    let open = OpenRequest::new(
        Place::worktree(Selector::Path(branch.ok_or("no branch is selected")?)),
        Naming::Exactly("agent-made".into()),
        Program::argv(["/bin/sh", "-c", "sleep 60"].map(str::to_owned).to_vec()),
    );
    let handle = match agent.open(&open) {
        Ok((terminal, _)) => terminal.handle,
        Err(error) => return Err(format!("the agent's open: {error}")),
    };
    let tabbed = |drawn: &mut Drawn, handle: &Handle| {
        drawn.cx.read(|cx| {
            let shell = shell.read(cx);
            let id = shell.shared.read(cx).terminals.tab_of(HostId::This, handle);
            id.is_some_and(|id| {
                (shell.shared.read(cx).workspace)
                    .terminal_tabs()
                    .any(|(_, tab)| tab == id)
            })
        })
    };
    wait_until(drawn, "the agent's terminal to get a tab", |drawn| {
        Ok(tabbed(drawn, &handle))
    })?;
    let shown = drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let id = shell.shared.read(cx).shown(shell.win)?.0;
        shell.shared.read(cx).terminals.handle_of(id).cloned()
    });
    if shown.as_ref() != Some(persons) {
        return Err("the agent's terminal took the focus from the person's".into());
    }
    said.push(format!("{}", drawn.save("agent-tab.png")?.display()));
    (agent.claim(&handle, false, None))
        .and_then(|_| agent.close_terminal(&handle))
        .map_err(|error| format!("the agent's close: {error}"))?;
    wait_until(drawn, "the agent's tab to go with its terminal", |drawn| {
        Ok(!tabbed(drawn, &handle))
    })?;
    said.push(
        "a terminal the agent opened got a tab, left the focus alone, and went with it".into(),
    );
    Ok(())
}

/// The agent attaches to terminal `handle` in control and claims it: the terminal as it shows
/// it, which it shows for as long as this is kept.
fn attach_and_claim(agent: &Connection, handle: &Handle) -> Result<Attachment> {
    let attached = agent
        .attach(handle, AttachOptions::control(None, None))
        .map_err(|error| format!("the agent's attach: {error}"))?;
    agent
        .claim(handle, false, None)
        .map_err(|error| format!("the agent's claim: {error}"))?;
    Ok(attached)
}

/// A session as an agent's relay opens one.
fn connect_agent(dir: &koyo_term_control::TermDir) -> Result<Arc<Connection>> {
    let hello = Hello::new(ClientKind::Relay, "visual-agent", "0");
    let pipe = koyo_daemon::connect(&dir.socket())
        .map_err(|error| format!("the agent couldn't reach the terminals: {error}"))?;
    let (connection, _) = Connection::on(pipe, &hello)
        .map_err(|error| format!("the agent couldn't connect: {error}"))?;
    Ok(connection)
}

/// What the daemon says to an agent's paste into the terminal it shows as `attached`, if it
/// refuses it within a few seconds.
fn refused(attached: &Attachment) -> Option<ErrorCode> {
    attached.typist.paste("echo agent\n").ok()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        if let Frame::Refused(error) = attached.frames.recv_timeout(left).ok()? {
            return Some(error.code);
        }
    }
}
