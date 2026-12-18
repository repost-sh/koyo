//! Hellos (`docs/app-control.md` 4). An agent in a Koyo terminal is welcomed with what
//! such agents may do once the terminal daemon says its terminal exists, and a chat's agent
//! once the window knows the chat, while Koyo tools are on. Any other client is
//! external: refused while external control is off; welcomed with its scopes once the person
//! has allowed it; else the person is asked in the window, once per client name however many
//! hellos wait, for two minutes. A Deny is remembered for ten minutes. A Cloud chat on a server,
//! whose call that server's gateway passed on from the chat's container's door, is welcomed as a
//! chat here is while the window shows it as a chat on that server. The person on a device of the
//! pool, which the gateway proved and named, is welcomed at once with what a device may do.

use std::time::Duration;

use gpui_kit::{App, AppContext as _, AsyncApp, PromptLevel, Task};
use koyo_agent::ids::ThreadId;
use koyo_app_api::ops::activity::Caller as Logged;
use koyo_app_api::{ControlError, ErrorCode, Introduction, Scope};
use koyo_gateway_control::DeviceId;
use koyo_rpc::DoorChat;
use koyo_term_control::{ClientError, Handle, TerminalRecord};

use super::activity::{ActivityKind, Decision};
use super::confirm::answered;
use super::exec::main_shell;
use super::caller::Came;
use super::{Answer, Caller, Control, Welcome, gate, policy};
use crate::place::HostId;
use crate::settings;

/// How long the prompt allowing a client waits for an answer.
pub(crate) const APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a client the person denied is refused without asking again.
pub(crate) const DENIAL_MEMORY: Duration = Duration::from_secs(600);

/// The hellos of one client name waiting on the person, and the prompt's number.
pub(crate) struct Approval {
    number: u64,
    waiting: Vec<(Caller, Answer<Welcome>)>,
}

/// Answers a session's opening, as the caller `came`, numbering the session: a welcome with the
/// grant, or why not.
pub(crate) fn hello(introduction: &Introduction, came: Came, reply: Answer<Welcome>, cx: &mut App) {
    let session = Control::number(cx);
    match came {
        Came::Here => said_hello(Caller::from_introduction(introduction, session), reply, cx),
        Came::Device(key) => reply(welcomed(Caller::device(introduction, key, session), cx)),
        Came::Chat { host, chat } => cloud_hello(introduction, (&host, &chat), session, reply, cx),
    }
}

/// Welcomes the agent of the Cloud chat `chat` on the server whose key is `host`, as that server's
/// gateway named it, while the window shows it as a chat on that server, in the worktree of its
/// pane: a chat-view chat as one here is; one in its provider's own CLI as the agent in the
/// terminal of its pane.
fn cloud_hello(
    introduction: &Introduction,
    (host, chat): (&str, &DoorChat),
    session: u64,
    reply: Answer<Welcome>,
    cx: &mut App,
) {
    let Ok(device) = host.parse::<DeviceId>() else {
        return reply(Err(ControlError::internal(format!(
            "The gateway named the chat's server by no key: {host}."
        ))));
    };
    let caller = Caller::in_cloud(introduction, HostId::Member(device), session);
    let unshown = |id: &str| {
        let unknown = format!("Koyo's window shows no chat {id} on that server.");
        Err(ControlError::not_found(unknown))
    };
    match chat {
        DoorChat::Chat(id) => {
            let shown = main_shell(cx).and_then(|(_, shell)| {
                let workspace = &shell.read(cx).shared.read(cx).workspace;
                let shown = workspace.find_chat_pane(caller.host, &ThreadId(id.clone()));
                let ((at, branch, _), _) = shown?;
                Some(workspace.projects[at].branches[branch].worktree.path.clone())
            });
            let Some(worktree) = shown else {
                return reply(unshown(id));
            };
            let caller = Caller {
                chat: Some(id.clone()),
                worktree: Some(worktree),
                ..caller
            };
            reply(welcomed(caller, cx));
        }
        DoorChat::Cli(id) => {
            let pane = main_shell(cx).and_then(|(_, shell)| {
                let shared = shell.read(cx).shared.read(cx);
                let (unit, pane) = (shared.workspace.cli_chats())
                    .find(|(unit, pane)| unit.host == caller.host && pane.chat.id == *id)?;
                let handle = shared.terminals.handle(pane.terminal)?.clone();
                Some((handle, unit.worktree.path.clone()))
            });
            let Some((handle, worktree)) = pane else {
                return reply(unshown(id));
            };
            let caller = Caller {
                terminal: Some(handle.0),
                in_cli_chat: true,
                worktree: Some(worktree),
                ..caller
            };
            reply(welcomed(caller, cx));
        }
    }
}

/// Answers the opening of a session on the app's socket, its caller who it says it is: an agent
/// in a Koyo chat or terminal once Koyo knows it, else an external client.
fn said_hello(caller: Caller, reply: Answer<Welcome>, cx: &mut App) {
    match (caller.chat.clone(), caller.terminal.clone()) {
        (Some(id), _) => chat_hello(caller, &id, reply, cx),
        (None, Some(handle)) => terminal_hello(caller, handle, reply, cx),
        (None, None) => external_hello(caller, reply, cx),
    }
}

/// Welcomes the agent of chat `id` with what the gate grants it, once the window knows the chat
/// on the caller's host. Before the window has heard that host's chats, a chat it doesn't know
/// may yet be one, so it may say hello again.
fn chat_hello(caller: Caller, id: &str, reply: Answer<Welcome>, cx: &mut App) {
    let grant = match gate::grant(&caller, cx) {
        Ok(grant) => grant,
        Err(refused) => return reply(Err(refused)),
    };
    let known = main_shell(cx).and_then(|(_, shell)| {
        let chats = shell.read(cx).shared.read(cx).chats_on(&caller.host)?;
        chats.read(cx).knows(&ThreadId(id.to_owned()))
    });
    reply(match known {
        Some(true) => Ok(Control::welcome(caller, grant, cx)),
        Some(false) => Err(ControlError::not_found(format!("Koyo has no chat {id}."))),
        None => Err(ControlError::not_found(
            "Koyo's window hasn't heard its chats from the agent host yet; try again in a moment.",
        )
        .retryable(true)),
    });
}

/// The welcome of `caller`, an agent in a terminal or a chat Koyo knows: what the gate grants
/// it now.
fn welcomed(caller: Caller, cx: &mut App) -> Result<Welcome, ControlError> {
    let grant = gate::grant(&caller, cx)?;
    Ok(Control::welcome(caller, grant, cx))
}

/// Welcomes an agent in Koyo terminal `handle` with what the gate grants it, once the daemon
/// says the terminal exists, which the window takes in if it hadn't heard of it
/// (`terminals/watch.rs`). The daemon's word also says whether the terminal draws a chat's
/// CLI, which makes its agent that chat's for as long as it calls.
fn terminal_hello(caller: Caller, handle: String, reply: Answer<Welcome>, cx: &mut App) {
    let welcomed = |draws_chat: bool, caller: Caller, cx: &mut App| {
        let caller = Caller {
            in_cli_chat: draws_chat,
            ..caller
        };
        welcomed(caller, cx)
    };
    let unknown = move || {
        ControlError::new(
            ErrorCode::TerminalNotFound,
            format!(
                "Koyo runs no terminal {handle}. Unset KOYO_TERMINAL to call as an external client."
            ),
        )
    };
    let wanted = Handle(caller.terminal.clone().unwrap_or_default());
    if let Some(draws_chat) = draws_chat_here(&wanted, cx) {
        return reply(welcomed(draws_chat, caller, cx));
    }
    let Some(listing) = daemon_terminals(cx) else {
        return reply(Err(unknown()));
    };
    cx.spawn(async move |cx: &mut AsyncApp| {
        let found = match listing.await {
            Ok(Some(terminals)) => terminals.into_iter().find(|record| record.handle == wanted),
            Ok(None) => None,
            Err(error) => {
                log::warn!("couldn't ask the terminal daemon about {wanted}: {error}");
                None
            }
        };
        let Some(record) = found else {
            return reply(Err(unknown()));
        };
        reply(cx.update(|cx| {
            if let Some((_, shell)) = main_shell(cx) {
                shell.update(cx, |shell, cx| {
                    (shell.shared).update(cx, |shared, cx| {
                        shared.terminal_heard(HostId::This, &record, cx);
                    });
                });
            }
            welcomed(record.chat.is_some(), caller, cx)
        }));
    })
    .detach();
}

/// Whether terminal `handle` draws a chat's CLI, if the window knows the terminal already.
fn draws_chat_here(handle: &Handle, cx: &App) -> Option<bool> {
    main_shell(cx).and_then(|(_, shell)| shell.read(cx).shared.read(cx).terminal_draws_chat(handle))
}

/// The terminals the daemon runs, asked off the main thread: none when no daemon runs.
fn daemon_terminals(cx: &mut App) -> Option<Task<Result<Option<Vec<TerminalRecord>>, ClientError>>> {
    #[cfg(test)]
    if !Control::get(cx).test_terminals.is_empty() {
        return Some(Task::ready(Ok(Some(Control::get(cx).test_terminals.clone()))));
    }
    let own = crate::hosts::Hosts::global(cx).own_terminals().cloned()?;
    Some(cx.background_spawn(async move {
        let Some(session) = own.connection_if_running()? else {
            return Ok(None);
        };
        let terminals = session.list_terminals(None, &[])?;
        Ok(Some(terminals.into_iter().map(|summary| summary.record).collect()))
    }))
}

/// Answers an external client's hello.
fn external_hello(caller: Caller, reply: Answer<Welcome>, cx: &mut App) {
    let name = caller.client.name.clone();
    if name.trim().is_empty() || Caller::agent_name(&name) {
        return reply(Err(ControlError::invalid_input(
            "A client's name can't be empty or start with `terminal:` or `chat:`.",
        )));
    }
    let policy = &settings::get(cx).external_control;
    if !policy.enabled {
        return reply(Err(ControlError::control_disabled()));
    }
    if let Some(client) = policy.client(&name) {
        let grant = client.scopes.clone();
        policy::touch(&name, cx);
        return reply(Ok(Control::welcome(caller, grant, cx)));
    }
    let control = Control::get_mut(cx);
    if control.denied.contains_key(&name) {
        return reply(Err(ControlError::user_declined(format!(
            "The person denied “{name}” control of Koyo lately. They can allow it in Koyo under Settings → MCP server."
        ))));
    }
    if let Some(approval) = control.approvals.get_mut(&name) {
        approval.waiting.push((caller, reply));
        return;
    }
    ask(caller, reply, cx);
}

/// Asks the person whether `caller`'s client may control Koyo, opening the window to ask
/// in first when it's closed.
fn ask(caller: Caller, reply: Answer<Welcome>, cx: &mut App) {
    if main_shell(cx).is_some() {
        return ask_in_window(caller, reply, cx);
    }
    crate::reopen_main_window(cx, move |opened, cx| {
        if let Err(error) = opened {
            let name = &caller.client.name;
            log::error!("couldn't open the window to ask about {name}: {error:#}");
        }
        ask_in_window(caller, reply, cx);
    });
}

/// Asks the person in the window, or answers that there's no window to ask in.
fn ask_in_window(caller: Caller, reply: Answer<Welcome>, cx: &mut App) {
    let name = caller.client.name.clone();
    let Some((window, _)) = main_shell(cx) else {
        return reply(Err(ControlError::internal(
            "Koyo couldn't open its window to ask the person.",
        )));
    };
    let question = format!("Allow “{name}” to control Koyo?");
    let detail = "It could read what the window shows and change it: select projects and worktrees, open and close tabs, add projects, create worktrees and save files. Settings → MCP server lists what each client may do.";
    let prompted = window.update(cx, |_, window, cx| {
        window.activate_window();
        window.prompt(
            PromptLevel::Info,
            &question,
            Some(detail),
            &["Allow", "Deny"],
            cx,
        )
    });
    let answer = match prompted {
        Ok(answer) => answer,
        Err(error) => {
            return reply(Err(ControlError::internal(format!(
                "Koyo couldn't ask the person: {error}"
            ))));
        }
    };
    let number = Control::number(cx);
    let control = Control::get_mut(cx);
    let waiting = vec![(caller, reply)];
    control
        .approvals
        .insert(name.clone(), Approval { number, waiting });
    let timeout = control.timeouts.approval;
    cx.spawn(async move |cx: &mut AsyncApp| {
        let decision = answered(answer, timeout, cx).await;
        cx.update(|cx| decide(&name, number, decision, cx));
    })
    .detach();
}

/// Answers the hellos waiting on prompt `number` for client `name` as the person decided,
/// unless they were answered already.
fn decide(name: &str, number: u64, decision: Decision, cx: &mut App) {
    let control = Control::get_mut(cx);
    if control
        .approvals
        .get(name)
        .is_none_or(|approval| approval.number != number)
    {
        return;
    }
    let Some(approval) = control.approvals.remove(name) else {
        return;
    };
    control
        .activity
        .record(Logged::Client(name.to_owned()), ActivityKind::Approval(decision));
    let refusal = match decision {
        Decision::Allowed => {
            policy::approve(name, cx);
            policy::touch(name, cx);
            let grant = (settings::get(cx).external_control.client(name)).map_or_else(
                || Scope::DEFAULT_GRANT.to_vec(),
                |client| client.scopes.clone(),
            );
            for (caller, reply) in approval.waiting {
                reply(Ok(Control::welcome(caller, grant.clone(), cx)));
            }
            return;
        }
        Decision::Denied => {
            remember_denial(name, cx);
            ControlError::user_declined(format!("The person denied “{name}” control of Koyo."))
        }
        Decision::TimedOut => ControlError::user_declined(format!(
            "The person didn't answer whether “{name}” may control Koyo in time."
        )),
    };
    for (_, reply) in approval.waiting {
        reply(Err(refusal.clone()));
    }
}

/// Refuses `name` without asking until the denial passes.
fn remember_denial(name: &str, cx: &mut App) {
    let number = Control::number(cx);
    let control = Control::get_mut(cx);
    control.denied.insert(name.to_owned(), number);
    let memory = control.timeouts.denial_memory;
    let name = name.to_owned();
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(memory).await;
        cx.update(|cx| {
            let denied = &mut Control::get_mut(cx).denied;
            if denied.get(&name) == Some(&number) {
                denied.remove(&name);
            }
        });
    })
    .detach();
}

/// Refuses every hello waiting on the person with `error`.
pub(crate) fn refuse_all(error: &ControlError, cx: &mut App) {
    let approvals = std::mem::take(&mut Control::get_mut(cx).approvals);
    for (_, approval) in approvals {
        for (_, reply) in approval.waiting {
            reply(Err(error.clone()));
        }
    }
}
