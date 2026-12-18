//! Chats, as a person's go: through the host, which runs them whether a tab shows them or not.
//! What a chat runs with is told as its composer shows it, which is what runs (`choices`).

mod choices;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use futures::future::{OptionFuture, join_all};
use gpui_kit::{App, AppContext as _, AsyncApp, Entity};
use koyo_agent::client::ClientError;
use koyo_agent::ids::{MessageId, ThreadId};
use koyo_agent::methods::{Catalog, Delivery, Rows, UpdateParams};
use koyo_agent::model::{Effort, ItemBody, Mode, Prompt, Status, ThreadSummary};
use koyo_agent::requests::RequestKind;
use koyo_app_api::ControlError;
use koyo_app_api::ops::chat::{
    ChatChanged, ChatChoicesInput, ChatCreateInput, ChatCreated, ChatInfo, ChatInput, ChatStopped,
    ChatListInput, ChatListOutput, ChatMessage, ChatNeeds, ChatReadInput, ChatReadOutput, ChatRole,
    ChatSendInput, ChatSent, ChatSetInput, ChatStatus,
};
use koyo_app_api::ops::chat::ChatChoices;
use koyo_app_api::ops::shared::PanePlace;

use self::choices::Asked;
use super::super::{Caller, policy};
use super::{Exec, info, main_shell, select, try_update_shell, window_closed};
use crate::chat::Chats;
use crate::chat::chosen::Settings;
use crate::chat::start::{Unstarted, start};
use crate::settings;
use crate::place::{HostId, Seat};
use crate::shell::Shell;

/// How many turns of a chat are read when the input doesn't say.
const TURNS_READ: u32 = 5;
/// The most turns of a chat a read gets.
const TURNS_MOST: u32 = 30;

/// The chats of the worktree `input` names, or of every worktree of the caller's host, each with what it runs with
/// by its checkout's catalog, asked for once for each checkout. Without an answer, a chat is told
/// as far as it chose.
pub(crate) fn list(
    caller: &Caller,
    input: &ChatListInput,
    cx: &mut App,
) -> Result<Exec<ChatListOutput>, ControlError> {
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let shell = shell.read(cx);
    let (chats, within) = if input.all == Some(true) {
        (chats_on(shell, &caller.host, cx)?, None)
    } else {
        let seat = worktree_seat(caller, shell, input.worktree.as_deref(), cx)?;
        (chats_on(shell, &seat.host, cx)?, Some(seat.path))
    };
    let summaries: Vec<ThreadSummary> = (chats.read(cx).latest_first(within.as_deref()))
        .into_iter()
        .cloned()
        .collect();
    let keys: BTreeSet<(String, String)> = summaries
        .iter()
        .map(|summary| (summary.provider.clone(), summary.cwd.clone()))
        .collect();
    let asking: Vec<_> = (keys.iter())
        .map(|(provider, cwd)| {
            chats.update(cx, |chats, cx| chats.ask_catalog(provider, Path::new(cwd), cx))
        })
        .collect();
    let chat_effort = settings::get(cx).chat_effort;
    Ok(Exec::Later(cx.background_spawn(async move {
        let answers = join_all(asking).await.into_iter();
        let catalogs: BTreeMap<(String, String), Catalog> = keys
            .into_iter()
            .zip(answers.map(Result::unwrap_or_default))
            .collect();
        let chats = (summaries.iter()).map(|summary| {
            let key = (summary.provider.clone(), summary.cwd.clone());
            chat_info(summary, &catalogs[&key], chat_effort)
        });
        Ok(ChatListOutput {
            chats: chats.collect(),
        })
    })))
}

/// What the worktree `input` names offers its chats, and what a new one runs with.
pub(crate) fn choices(
    caller: &Caller,
    input: &ChatChoicesInput,
    cx: &mut App,
) -> Result<Exec<ChatChoices>, ControlError> {
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let seat = worktree_seat(caller, shell.read(cx), input.worktree.as_deref(), cx)?;
    let provider = resolve_provider(input.provider.as_deref(), cx);
    let chats = chats_on(shell.read(cx), &seat.host, cx)?;
    let asking = chats.update(cx, |chats, cx| chats.ask_catalog(&provider, &seat.path, cx));
    let chat_effort = settings::get(cx).chat_effort;
    Ok(Exec::Later(cx.background_spawn(async move {
        let catalog = asking.await.map_err(|error| refused(ASK_CHOICES, &error))?;
        Ok(choices::choices(&catalog, chat_effort))
    })))
}

/// What's asked of the host to learn what a checkout's chats can run with.
const ASK_CHOICES: &str = "ask the agent what this worktree's chats can run with";

/// The worktree `selector` names, as `select::worktree` picks it: its host, and its folder there.
fn worktree_seat(
    caller: &Caller,
    shell: &Shell,
    selector: Option<&str>,
    cx: &App,
) -> Result<Seat, ControlError> {
    let workspace = &shell.shared.read(cx).workspace;
    let (project, branch) = select::worktree(caller, workspace, selector, None)?;
    Ok(workspace.projects[project].branches[branch].seat())
}

/// `host`'s chats, which a worktree there has.
fn chats_on(shell: &Shell, host: &HostId, cx: &App) -> Result<Entity<Chats>, ControlError> {
    (shell.shared.read(cx).chats_on(host).cloned())
        .ok_or_else(|| ControlError::not_found("Koyo doesn't reach that worktree's host's chats."))
}

fn chat_info(summary: &ThreadSummary, catalog: &Catalog, chat_effort: Effort) -> ChatInfo {
    let chosen = Settings::of_summary(summary);
    ChatInfo {
        runs_with: choices::runs_with(&chosen, catalog, chat_effort),
        id: summary.id.0.clone(),
        title: summary.title.clone(),
        provider: Some(summary.provider.clone()),
        worktree: summary.cwd.clone(),
        status: status(summary.status),
        needs: summary.needs.map(|needs| match needs {
            RequestKind::Approval => ChatNeeds::Approval,
            RequestKind::Question => ChatNeeds::Question,
            RequestKind::Plan => ChatNeeds::Plan,
        }),
        queued: summary.queued,
        unread: summary.unread,
        open: summary.tab_open,
        updated_at: (chrono::DateTime::parse_from_rfc3339(&summary.updated_at.0).ok())
            .and_then(|time| u64::try_from(time.timestamp_millis()).ok()),
    }
}

fn status(status: Status) -> ChatStatus {
    match status {
        Status::Idle => ChatStatus::Idle,
        Status::Working => ChatStatus::Working,
        Status::Failed => ChatStatus::Failed,
    }
}

/// What was said in the latest turns of the chat `input` names.
pub(crate) fn read(input: &ChatReadInput, cx: &mut App) -> Result<Exec<ChatReadOutput>, ControlError> {
    let id = ThreadId(input.chat.clone());
    let (chats, summary) = known(&id, cx)?;
    let turns = input.turns.unwrap_or(TURNS_READ).clamp(1, TURNS_MOST);
    let rows = chats.read(cx).history(&id, None, turns, cx);
    Ok(Exec::Later(cx.background_spawn(async move {
        let rows = rows
            .await
            .map_err(|error| refused("read the chat", &error))?;
        Ok(ChatReadOutput {
            status: status(summary.status),
            messages: messages(rows),
        })
    })))
}

fn messages(rows: Rows) -> Vec<ChatMessage> {
    (rows.items.into_iter())
        .filter_map(|item| match item.body {
            ItemBody::UserMessage(message) => Some(ChatMessage {
                role: ChatRole::User,
                text: message.text,
            }),
            ItemBody::AssistantText(text) => Some(ChatMessage {
                role: ChatRole::Assistant,
                text: text.text,
            }),
            _ => None,
        })
        .collect()
}

/// Shows the chat `input` names.
pub(crate) fn open(input: &ChatInput, cx: &mut App) -> Result<PanePlace, ControlError> {
    let id = ThreadId(input.chat.clone());
    let host = known(&id, cx)?.0.read(cx).host();
    try_update_shell(cx, |shell, _, cx| {
        let pane = shell.open_chat(host, &id, cx).ok_or_else(|| {
            ControlError::not_found(format!(
                "No chat in a checkout Koyo lists has the id `{id}`. `chat_list` lists them."
            ))
        })?;
        info::place(shell, pane, cx)
    })
}

/// Starts a chat in the worktree `input` names, on its host, on what it asks for as the catalog
/// of that checkout offers it, in a tab of its own, and says its text to it: the tab shown when
/// `select` says, or as the person set what agents open to show.
pub(crate) fn create(
    caller: &Caller,
    input: ChatCreateInput,
    cx: &mut App,
) -> Result<Exec<ChatCreated>, ControlError> {
    let prompt = prompt(input.text.clone())?;
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let shell = shell.read(cx);
    let worktree = worktree_seat(caller, shell, input.worktree.as_deref(), cx)?;
    let provider = resolve_provider(input.provider.as_deref(), cx);
    let chats = chats_on(shell, &worktree.host, cx)?;
    let callers = chats_on(shell, &caller.host, cx)?;
    let own = OptionFuture::from(caller_mode(caller, &callers, cx));
    let chat_effort = settings::get(cx).chat_effort;
    let select = policy::shows(input.select, cx);
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        let own = own.await;
        let asked = Asked::of(&input);
        let choose = |catalog: &Catalog| {
            choices::chosen_for(&provider, &asked, catalog, chat_effort, own)
        };
        let started = start(&chats, (&provider, &worktree.path), choose, None, cx).await;
        let (thread, catalog) = started.map_err(|unstarted| match unstarted {
            Unstarted::Catalog(error) => refused(ASK_CHOICES, &error),
            Unstarted::Chosen(error) => error,
            Unstarted::Made(error) => refused("start a chat", &error),
        })?;
        let runs_with = choices::runs_with(&Settings::of(&thread), &catalog, chat_effort);
        let thread_provider = thread.provider;
        let id = thread.id;
        let sent = cx.update(|cx| chats.read(cx).send(&id, prompt, Delivery::Auto));
        sent.await
            .map_err(|error| refused("say that to the new chat", &error))?;
        cx.update(|cx| {
            try_update_shell(cx, |shell, window, cx| {
                let pane = (shell.shared)
                    .update(cx, |shared, cx| {
                        shared.add_chat(&worktree, id.clone(), &thread_provider, select, cx)
                    })
                    .ok_or_else(|| {
                        ControlError::not_found("The worktree went before its chat could show.")
                    })?;
                if select {
                    shell.follow_selection(window, cx);
                }
                Ok(ChatCreated {
                    chat: id.0.clone(),
                    place: info::place(shell, pane, cx)?,
                    runs_with,
                })
            })
        })
    })))
}

/// Says the text of `input` to its chat, at the effort its composer shows, as the composer has a
/// chat take it with each message: one that chose none, or one its model can't run at, takes it
/// first, so what shows is what runs.
pub(crate) fn send(input: ChatSendInput, cx: &mut App) -> Result<Exec<ChatSent>, ControlError> {
    let id = ThreadId(input.chat);
    let prompt = prompt(input.text)?;
    let delivery = if input.queue == Some(true) {
        Delivery::Queue
    } else {
        Delivery::Auto
    };
    let (chats, summary) = known(&id, cx)?;
    let asking = catalog_of(&chats, &summary, cx);
    let chat_effort = settings::get(cx).chat_effort;
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        let chosen = Settings::of_summary(&summary);
        let catalog = asking.await.ok();
        let settled =
            catalog.and_then(|catalog| choices::to_settle(&chosen, &catalog, chat_effort));
        if let Some(effort) = settled {
            let params = UpdateParams {
                effort: Some(Some(effort)),
                ..UpdateParams::of(id.clone())
            };
            let changed = cx.update(|cx| chats.read(cx).change(params));
            changed
                .await
                .map_err(|error| refused("set the chat's effort", &error))?;
        }
        let sent = cx.update(|cx| chats.read(cx).send(&id, prompt, delivery));
        let sent = sent
            .await
            .map_err(|error| refused("say that to the chat", &error))?;
        Ok(ChatSent {
            turn: sent.run_id.0,
        })
    })))
}

/// Changes what the chat `input` names runs with, as its composer's chips would, checked against
/// its checkout's catalog: the host hears only what changes, and the answer says what the chat
/// runs with then.
pub(crate) fn set(
    caller: &Caller,
    input: ChatSetInput,
    cx: &mut App,
) -> Result<Exec<ChatChanged>, ControlError> {
    let id = ThreadId(input.chat.clone());
    let (chats, summary) = known(&id, cx)?;
    if !Asked::of_set(&input).asks() {
        return Err(ControlError::invalid_input(
            "There's nothing to change: give a `model`, `effort`, `mode`, `fast` or `plan`.",
        ));
    }
    let asking = catalog_of(&chats, &summary, cx);
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let callers = chats_on(shell.read(cx), &caller.host, cx)?;
    let own = OptionFuture::from(caller_mode(caller, &callers, cx));
    let chat_effort = settings::get(cx).chat_effort;
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        let catalog = asking.await.map_err(|error| refused(ASK_CHOICES, &error))?;
        let asked = Asked::of_set(&input);
        let current = Settings::of_summary(&summary);
        let next = choices::changed_by(&current, &asked, &catalog, own.await)?;
        let params = choices::changes(&current, &next, &asked, id);
        let changed = cx.update(|cx| chats.read(cx).change(params));
        let thread = changed
            .await
            .map_err(|error| refused("change the chat", &error))?;
        Ok(ChatChanged {
            runs_with: choices::runs_with(&Settings::of(&thread), &catalog, chat_effort),
        })
    })))
}

/// The mode the chat whose agent calls runs in, above which it gives no chat a mode (decided
/// 2026-11-11): what it chose, or else what its checkout's chats get by the person's and the
/// agent's settings. `None` for a caller that isn't a chat's agent. A chat whose mode Koyo can't
/// tell counts as asking first.
fn caller_mode(
    caller: &Caller,
    chats: &Entity<Chats>,
    cx: &mut App,
) -> Option<impl Future<Output = Mode> + use<>> {
    let id = ThreadId(caller.chat.clone()?);
    let summary = chats.read(cx).summary(&id).cloned();
    let chosen = summary
        .as_ref()
        .map(Settings::of_summary)
        .unwrap_or_default();
    let asking = (summary.filter(|_| chosen.permission.is_none()))
        .map(|summary| catalog_of(chats, &summary, cx));
    let asking = OptionFuture::from(asking);
    Some(async move {
        let default = (asking.await)
            .and_then(Result::ok)
            .and_then(|catalog| catalog.default_mode);
        chosen.mode_by(default)
    })
}

/// Asks what the chat `input` names is running to stop.
pub(crate) fn stop(input: &ChatInput, cx: &mut App) -> Result<ChatStopped, ControlError> {
    let id = ThreadId(input.chat.clone());
    known(&id, cx)?
        .0
        .update(cx, |chats, cx| chats.stop(&id, cx));
    Ok(ChatStopped {})
}

/// The chats of the host chat `id` is on, whichever the window follows, and what they know of
/// it. A subagent's isn't one: it's its parent's to run.
fn known(id: &ThreadId, cx: &App) -> Result<(Entity<Chats>, ThreadSummary), ControlError> {
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let shared = shell.read(cx).shared.read(cx);
    let mut hosts = shared.chat_tabs.hosts();
    let found =
        hosts.find_map(|(_, chats)| Some((chats.clone(), chats.read(cx).summary(id)?.clone())));
    found.ok_or_else(|| {
        ControlError::not_found(format!(
            "No chat has the id `{id}`. `chat_list` lists them."
        ))
    })
}

fn prompt(text: String) -> Result<Prompt, ControlError> {
    if text.trim().is_empty() {
        return Err(ControlError::invalid_input(
            "There's nothing in `text` to say.",
        ));
    }
    Ok(Prompt {
        message_id: MessageId::fresh(),
        text,
        attachments: Vec::new(),
    })
}

fn resolve_provider(asked: Option<&str>, cx: &App) -> String {
    asked.map_or_else(
        || settings::get(cx).default_chat_provider.clone(),
        str::to_owned,
    )
}

fn catalog_of(
    chats: &Entity<Chats>,
    summary: &ThreadSummary,
    cx: &mut App,
) -> gpui_kit::Task<Result<Catalog, ClientError>> {
    chats.update(cx, |chats, cx| {
        chats.ask_catalog(&summary.provider, Path::new(&summary.cwd), cx)
    })
}

fn refused(what: &str, error: &ClientError) -> ControlError {
    ControlError::internal(format!("Koyo couldn't {what}: {error}"))
}
