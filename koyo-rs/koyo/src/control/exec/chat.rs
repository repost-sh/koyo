//! Chats, as a person's go: through the host, which runs them whether a tab shows them or not.
//! What a chat runs with is told as its composer shows it, which is what runs (`choices`). Each
//! on the chat or the worktree its resolver found, found again after each wait.

mod choices;

use std::collections::BTreeMap;

use futures::future::{OptionFuture, join_all};
use koyo_agent::client::ClientError;
use koyo_agent::protocol::ids::MessageId;
use koyo_agent::protocol::methods::{Catalog, Delivery, Rows, UpdateParams};
use koyo_agent::protocol::model::{Effort, ItemBody, Prompt, Status, ThreadSummary};
use koyo_agent::protocol::requests::RequestKind;
use koyo_app_control::ControlError;
use koyo_app_control::ops::chat::{
    ChatChanged, ChatChoicesInput, ChatCreateInput, ChatCreated, ChatInfo, ChatInput,
    ChatListInput, ChatListOutput, ChatMessage, ChatNeeds, ChatReadInput, ChatReadOutput, ChatRole,
    ChatSendInput, ChatSent, ChatSetInput, ChatStatus,
};
use serde_json::Value;

use self::choices::Asked;
use super::{Exec, output};
use crate::chat::chosen::Settings;
use crate::chat::start::Unstarted;
use crate::control::seen::{ChatsRead, Later, Seen};

/// How many turns of a chat are read when the input doesn't say.
const TURNS_READ: u32 = 5;
/// The most turns of a chat a read gets.
const TURNS_MOST: u32 = 30;

/// The chats of the worktree `input` names, or of every worktree, each with what it runs with
/// by its checkout's catalog, asked for once for each checkout. Without an answer, a chat is told
/// as far as it chose.
pub(crate) fn list(seen: &mut Seen, input: &ChatListInput) -> Result<Exec, ControlError> {
    let worktree = if input.all == Some(true) {
        None
    } else {
        Some(seen.worktree(input.worktree.as_deref(), None)?)
    };
    let ChatsRead { summaries, catalogs } = seen.chats(worktree.as_ref())?;
    let chat_effort = seen.chat_effort();
    Ok(Exec::Later(seen.later(async move |_: &mut Later| {
        let (keys, asking): (Vec<_>, Vec<_>) = catalogs.into_iter().unzip();
        let answers = join_all(asking).await.into_iter();
        let catalogs: BTreeMap<(String, String), Catalog> = keys
            .into_iter()
            .zip(answers.map(Result::unwrap_or_default))
            .collect();
        let chats = (summaries.iter()).map(|summary| {
            let key = (summary.provider.clone(), summary.cwd.clone());
            chat_info(summary, &catalogs[&key], chat_effort)
        });
        output(&ChatListOutput {
            chats: chats.collect(),
        })
    })))
}

/// What the worktree `input` names offers its chats, and what a new one runs with.
pub(crate) fn choices(seen: &mut Seen, input: &ChatChoicesInput) -> Result<Exec, ControlError> {
    let worktree = seen.worktree(input.worktree.as_deref(), None)?;
    let provider = seen.chat_provider(input.provider.as_deref());
    let asking = seen.worktree_catalog(&worktree, &provider)?;
    let chat_effort = seen.chat_effort();
    Ok(Exec::Later(seen.later(async move |_: &mut Later| {
        let catalog = asking.await.map_err(|error| refused(ASK_CHOICES, &error))?;
        output(&choices::choices(&catalog, chat_effort))
    })))
}

/// What's asked of the host to learn what a checkout's chats can run with.
const ASK_CHOICES: &str = "ask the agent what this worktree's chats can run with";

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
        updated_at: summary.updated_at.0.clone(),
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
pub(crate) fn read(seen: &mut Seen, input: &ChatReadInput) -> Result<Exec, ControlError> {
    let chat = seen.chat(&input.chat)?;
    let summary = seen.chat_summary(&chat)?;
    let turns = input.turns.unwrap_or(TURNS_READ).clamp(1, TURNS_MOST);
    let rows = seen.history(&chat, turns)?;
    Ok(Exec::Later(seen.later(async move |_: &mut Later| {
        let rows = rows
            .await
            .map_err(|error| refused("read the chat", &error))?;
        output(&ChatReadOutput {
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
pub(crate) fn open(seen: &mut Seen, input: &ChatInput) -> Result<Value, ControlError> {
    let chat = seen.chat(&input.chat)?;
    let pane = seen.open_chat(&chat)?;
    output(&seen.place(pane)?)
}

/// Starts a chat in the worktree `input` names, on its host, on what it asks for as the catalog
/// of that checkout offers it, in a tab of its own, and says its text to it: the tab shown when
/// `select` says, or as the person set what agents open to show. The worktree is found again
/// after each wait, so the chat is made and shown where it was asked, or not at all.
pub(crate) fn create(seen: &mut Seen, input: ChatCreateInput) -> Result<Exec, ControlError> {
    let prompt = prompt(input.text.clone())?;
    let worktree = seen.worktree(input.worktree.as_deref(), None)?;
    let provider = seen.chat_provider(input.provider.as_deref());
    let own = OptionFuture::from(seen.own_mode());
    let chat_effort = seen.chat_effort();
    let select = seen.shows(input.select);
    Ok(Exec::Later(seen.later(async move |later: &mut Later| {
        let own = own.await;
        let asked = Asked::of(&input);
        let choose = |catalog: &Catalog| {
            choices::chosen_for(&provider, &asked, catalog, chat_effort, own)
        };
        let started = later.start_chat((&worktree, &provider), choose).await?;
        let (chat, thread, catalog) = started.map_err(|unstarted| match unstarted {
            Unstarted::Catalog(error) => refused(ASK_CHOICES, &error),
            Unstarted::Chosen(error) => error,
            Unstarted::Made(error) => refused("start a chat", &error),
        })?;
        let runs_with = choices::runs_with(&Settings::of(&thread), &catalog, chat_effort);
        let sent = later.update(|seen| seen.send(&chat, prompt, Delivery::Auto))?;
        sent.await
            .map_err(|error| refused("say that to the new chat", &error))?;
        later.update(|seen| {
            let pane = seen.show_chat((&worktree, &chat), &thread.provider, select)?;
            output(&ChatCreated {
                chat: thread.id.0.clone(),
                place: seen.place(pane)?,
                runs_with,
            })
        })
    })))
}

/// Says the text of `input` to its chat, at the effort its composer shows, as the composer has a
/// chat take it with each message: one that chose none, or one its model can't run at, takes it
/// first, so what shows is what runs.
pub(crate) fn send(seen: &mut Seen, input: ChatSendInput) -> Result<Exec, ControlError> {
    let chat = seen.chat(&input.chat)?;
    let prompt = prompt(input.text)?;
    let delivery = if input.queue == Some(true) {
        Delivery::Queue
    } else {
        Delivery::Auto
    };
    let summary = seen.chat_summary(&chat)?;
    let asking = seen.chat_catalog(&chat)?;
    let chat_effort = seen.chat_effort();
    Ok(Exec::Later(seen.later(async move |later: &mut Later| {
        let chosen = Settings::of_summary(&summary);
        let catalog = asking.await.ok();
        let settled =
            catalog.and_then(|catalog| choices::to_settle(&chosen, &catalog, chat_effort));
        if let Some(effort) = settled {
            let params = UpdateParams {
                effort: Some(Some(effort)),
                ..UpdateParams::of(summary.id.clone())
            };
            let changed = later.update(|seen| seen.change_chat(&chat, params))?;
            changed
                .await
                .map_err(|error| refused("set the chat's effort", &error))?;
        }
        let sent = later.update(|seen| seen.send(&chat, prompt, delivery))?;
        let sent = sent
            .await
            .map_err(|error| refused("say that to the chat", &error))?;
        output(&ChatSent {
            turn: sent.run_id.0,
        })
    })))
}

/// Changes what the chat `input` names runs with, as its composer's chips would, checked against
/// its checkout's catalog: the host hears only what changes, and the answer says what the chat
/// runs with then.
pub(crate) fn set(seen: &mut Seen, input: ChatSetInput) -> Result<Exec, ControlError> {
    let chat = seen.chat(&input.chat)?;
    let summary = seen.chat_summary(&chat)?;
    if !Asked::of_set(&input).asks() {
        return Err(ControlError::invalid_input(
            "There's nothing to change: give a `model`, `effort`, `mode`, `fast` or `plan`.",
        ));
    }
    let asking = seen.chat_catalog(&chat)?;
    let own = OptionFuture::from(seen.own_mode());
    let chat_effort = seen.chat_effort();
    Ok(Exec::Later(seen.later(async move |later: &mut Later| {
        let catalog = asking.await.map_err(|error| refused(ASK_CHOICES, &error))?;
        let asked = Asked::of_set(&input);
        let current = Settings::of_summary(&summary);
        let next = choices::changed_by(&current, &asked, &catalog, own.await)?;
        let params = choices::changes(&current, &next, &asked, summary.id.clone());
        let changed = later.update(|seen| seen.change_chat(&chat, params))?;
        let thread = changed
            .await
            .map_err(|error| refused("change the chat", &error))?;
        output(&ChatChanged {
            chat: input.chat,
            runs_with: choices::runs_with(&Settings::of(&thread), &catalog, chat_effort),
        })
    })))
}

/// Asks what the chat `input` names is running to stop.
pub(crate) fn stop(seen: &mut Seen, input: &ChatInput) -> Result<Value, ControlError> {
    let chat = seen.chat(&input.chat)?;
    seen.stop_chat(&chat)?;
    output(input)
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

fn refused(what: &str, error: &ClientError) -> ControlError {
    ControlError::internal(format!("Koyo couldn't {what}: {error}"))
}
