//! The terminal's state as the person sees it (`docs/terminals.md` 5.6, 5.7, 7.4): the
//! status following the shell's marks, an agent holding the terminal, the person's typing
//! refused while it does, Take control making it the person's, the agent refused from then
//! on, and Stop, which gives it back; a terminal the agent opens appearing as a tab without
//! taking the focus, and going with its tab when the agent closes it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_term::TermClient;
use koyo_term_control::{
    AttachMode, ClientKind, Connection, ErrorCode, Event, EventKind, Handle, Hello, LogKind,
    Message, Naming, OpenRequest, Place, Program, RequestBody, ResponseBody, Selector, Status,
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
        let id = shell.shown()?.0;
        shell.terminals.state_of(id).cloned()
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
        let id = shell.shown()?.0;
        Some((
            shell.own_terminals(cx)?,
            shell.terminals.handle_of(id)?.clone(),
        ))
    });
    let (own, handle) = found.ok_or("the shown terminal isn't known yet")?;
    let (agent, heard) = connect_agent(own.daemon().dir())?;
    let dir = own.daemon().dir().clone();
    let client = own.client;
    let index = attach_and_claim(&agent, &handle)?;
    holds(drawn, "the bar to show the agent", |state| {
        state
            .agent()
            .is_some_and(|agent| agent.label == "visual-agent")
    })?;
    said.push(format!("{}", drawn.save("agent.png")?.display()));

    person_takes_control(drawn, (&client, &dir), (&agent, &heard), (index, &handle), said)?;

    let release = RequestBody::Release {
        handle: handle.clone(),
    };
    client
        .request(release)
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
        let branch = shell.workspace.branch().map(crate::model::BranchUnit::seat);
        branch.map_or(0, |at| shell.terminals_needing_input(&at))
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
    (agent, heard): (&Connection, &impl Fn(Duration) -> Option<Message>),
    (index, handle): (u32, &Handle),
    said: &mut Vec<String>,
) -> Result<()> {
    type_line(drawn, "echo mine")?;
    let activity = dir.journal(handle, LogKind::Activity);
    wait_until(drawn, "the daemon to refuse the person's typing", |_| {
        Ok(std::fs::read_to_string(&activity)
            .is_ok_and(|logged| logged.contains("tried to write: pressed enter")))
    })?;
    said.push("the person's typing was refused while the agent held the terminal".into());

    let take = RequestBody::Claim {
        handle: handle.clone(),
        takeover: false,
        reason: None,
    };
    client
        .request(take)
        .map_err(|error| format!("taking control: {error}"))?;
    holds(drawn, "the terminal to be the person's", State::yours)?;
    type_line(drawn, "echo yours")?;
    wait(drawn, "the person's command", |text| {
        text.lines().any(|line| line == "yours")
    })?;
    said.push(format!("{}", drawn.save("taken.png")?.display()));
    match refused(agent, heard, (index, handle)) {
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
        shell
            .workspace
            .branch()
            .map(|unit| unit.worktree.path.clone())
    });
    let open = OpenRequest::new(
        Place::worktree(Selector::Path(branch.ok_or("no branch is selected")?)),
        Naming::Exactly("agent-made".into()),
        Program::argv(["/bin/sh", "-c", "sleep 60"].map(str::to_owned).to_vec()),
    );
    let handle = match agent.request(RequestBody::Open(open)) {
        Ok(ResponseBody::Opened { terminal, .. }) => terminal.handle,
        other => return Err(format!("the agent's open: {other:?}")),
    };
    let tabbed = |drawn: &mut Drawn, handle: &Handle| {
        drawn.cx.read(|cx| {
            let shell = shell.read(cx);
            let id = shell.terminals.tab_of(HostId::This, handle);
            id.is_some_and(|id| shell.workspace.terminal_tabs().any(|(_, tab)| tab == id))
        })
    };
    wait_until(drawn, "the agent's terminal to get a tab", |drawn| {
        Ok(tabbed(drawn, &handle))
    })?;
    let shown = drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let id = shell.shown()?.0;
        shell.terminals.handle_of(id).cloned()
    });
    if shown.as_ref() != Some(persons) {
        return Err("the agent's terminal took the focus from the person's".into());
    }
    said.push(format!("{}", drawn.save("agent-tab.png")?.display()));
    let claim = RequestBody::Claim {
        handle: handle.clone(),
        takeover: false,
        reason: None,
    };
    let close = RequestBody::Close {
        handle: handle.clone(),
        force: true,
    };
    (agent.request(claim).and_then(|_| agent.request(close)))
        .map_err(|error| format!("the agent's close: {error}"))?;
    wait_until(drawn, "the agent's tab to go with its terminal", |drawn| {
        Ok(!tabbed(drawn, &handle))
    })?;
    said.push(
        "a terminal the agent opened got a tab, left the focus alone, and went with it".into(),
    );
    Ok(())
}

/// The agent attaches to terminal `handle` in control and claims it: the index it's attached
/// at.
fn attach_and_claim(agent: &Connection, handle: &Handle) -> Result<u32> {
    let attach = RequestBody::Attach {
        handle: handle.clone(),
        size: None,
        mode: AttachMode::Control,
        since_offset: None,
    };
    let attached = agent
        .request(attach)
        .map_err(|error| format!("the agent's attach: {error}"))?;
    let ResponseBody::Attached { index, .. } = attached else {
        return Err(format!("the agent's attach was answered with {attached:?}"));
    };
    let claim = RequestBody::Claim {
        handle: handle.clone(),
        takeover: false,
        reason: None,
    };
    agent
        .request(claim)
        .map_err(|error| format!("the agent's claim: {error}"))?;
    Ok(index)
}

/// A connection as an agent's relay makes one, and what it hears next within a time.
fn connect_agent(
    dir: &koyo_term_control::TermDir,
) -> Result<(
    Arc<Connection>,
    impl Fn(Duration) -> Option<Message> + use<>,
)> {
    let hello = Hello::new(ClientKind::Relay, "visual-agent", "0");
    let (tx, inbox) = koyo_term_control::client::inbox();
    let stream = koyo_daemon::connect(&dir.socket())
        .map_err(|error| format!("the agent couldn't connect: {error}"))?;
    let (connection, _) = Connection::over(stream, &hello, tx)
        .map_err(|error| format!("the agent couldn't connect: {error}"))?;
    Ok((connection, move |within| inbox.recv_timeout(within).ok()))
}

/// What the daemon says to an agent's paste into the terminal it attached at `index`, if it
/// refuses it within a few seconds.
fn refused(
    agent: &Connection,
    heard: &impl Fn(Duration) -> Option<Message>,
    (index, handle): (u32, &Handle),
) -> Option<ErrorCode> {
    agent.paste(index, "echo agent\n").ok()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        if let Message::Event(Event {
            handle: of,
            kind: EventKind::Refused { error },
        }) = heard(left)?
            && of == *handle
        {
            return Some(error.code);
        }
    }
}
