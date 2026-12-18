//! A chat in its provider's own CLI as its worktree moves (`docs/hosts.md` 4.1, 5.1): opened on
//! this Mac in the worktree that moves and spoken to, its tab follows the worktree to the second
//! host, where its new CLI resumes the conversation that went with it. The fake provider's CLI
//! says the conversation it's in as it starts: a host's first CLI chat gets the conversation
//! `fake-1`, so a chat opened and closed first makes the one that moves another's, which a
//! fresh chat on the second host couldn't be.

use gpui_kit::{Entity, Focusable as _};
use koyo_term::TerminalView;

use super::super::super::drive::type_line;
use super::super::{PATIENCE, host_named, in_focus};
use crate::model::CliChatPane;
use crate::place::HostId;
use crate::visual::{Drawn, Result};

/// What the fake provider's CLI says as it starts, before the conversation it's in.
const IN_CONVERSATION: &str = "Fake CLI in conversation ";
/// What the person says to the chat's CLI before the move.
const BEFORE: &str = "Hello CLI before the move";
/// And after it.
const AFTER: &str = "Hello CLI after the move";

/// A chat in the fake provider's CLI opened in the checkout selected, after one opened and closed
/// there first, and told `BEFORE`, saved as `cli-chat-before.png`: the chat, and the
/// conversation its CLI said it's in.
pub(super) fn opened(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<(CliChatPane, String)> {
    let first = open(drawn)?;
    let first_in = conversation(drawn, &first)?;
    let (shell, window) = (drawn.shell.clone(), drawn.window);
    (drawn.cx)
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let shown = shell.shared.read(cx).workspace.shown_tab(shell.win);
                if let Some(at) = shown {
                    shell.close_tab_at(at, window, cx);
                }
            });
        })
        .map_err(|error| error.to_string())?;
    let chat = open(drawn)?;
    let conversation = conversation(drawn, &chat)?;
    if conversation == first_in {
        return Err(format!("both chats' CLIs said they're in {conversation}"));
    }
    say(drawn, &chat, BEFORE)?;
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("cli-chat-before.png")?.display()));
    said.push(format!(
        "a chat in the fake CLI opened in the worktree, in conversation {conversation}, after \
         one in {first_in} closed, and heard {BEFORE:?}"
    ));
    Ok((chat, conversation))
}

/// The chat `chat`, its worktree now on `to`, shown: its new CLI there resumes `conversation`,
/// and hears `AFTER`. Saved as `cli-chat-moved.png`.
pub(super) fn resumed(
    drawn: &mut Drawn,
    (chat, conversation): (&CliChatPane, &str),
    to: HostId,
    said: &mut Vec<String>,
) -> Result<()> {
    if !drawn.show_pane(|pane| pane.cli_chat().is_some_and(|shown| shown.chat == chat.chat)) {
        return Err("the CLI chat's tab didn't follow the worktree".into());
    }
    let on = host_of(drawn, chat);
    if on != Some(to) {
        return Err(format!("the CLI chat's terminal is on {on:?}, not {to:?}"));
    }
    let now = self::conversation(drawn, chat)?;
    if now != conversation {
        return Err(format!("the CLI chat's new CLI is in {now}, not {conversation}"));
    }
    say(drawn, chat, AFTER)?;
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("cli-chat-moved.png")?.display()));
    let name = drawn.cx.read(|cx| host_named(to, cx));
    said.push(format!(
        "the CLI chat's tab followed the worktree to {name}, its new CLI there in conversation \
         {now}, as before the move, and heard {AFTER:?}"
    ));
    Ok(())
}

/// A new chat in the fake provider's CLI, in a tab on the checkout selected, as a person opens
/// one.
fn open(drawn: &mut Drawn) -> Result<CliChatPane> {
    let shell = drawn.shell.clone();
    let chat = drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            let pane = (shell.shared).update(cx, |shared, cx| shared.cli_chat_pane("fake", cx));
            let chat = pane.cli_chat().cloned();
            shell.open_new_chat(pane, cx);
            chat
        })
    });
    chat.ok_or_else(|| "the new chat's pane isn't a chat in its CLI".into())
}

/// The host the terminal that draws `chat` runs on, once it's opened.
fn host_of(drawn: &Drawn, chat: &CliChatPane) -> Option<HostId> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| shell.read(cx).shared.read(cx).terminals.host_of_tab(chat.terminal))
}

/// The view of the terminal that draws `chat`, once it's made.
fn view(drawn: &Drawn, chat: &CliChatPane) -> Option<Entity<TerminalView>> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| shell.read(cx).shared.read(cx).terminals.view(chat.terminal))
}

/// What the terminal that draws `chat` shows, a line per row from the top.
fn text(drawn: &Drawn, chat: &CliChatPane) -> String {
    let view = view(drawn, chat);
    (view.map(|view| drawn.cx.read(|cx| view.read(cx).text()))).unwrap_or_default()
}

/// Draws until the terminal that draws `chat` shows a line that is `done`, or says what it
/// showed.
fn shows(
    drawn: &mut Drawn,
    chat: &CliChatPane,
    what: &str,
    done: impl Fn(&str) -> bool,
) -> Result<()> {
    (drawn.until(PATIENCE, |drawn| Ok(text(drawn, chat).lines().any(&done))))
        .map_err(|error| format!("waiting for {what}: {error}; it showed {:?}", text(drawn, chat)))
}

/// The conversation the CLI of `chat` says it's in, once it started.
fn conversation(drawn: &mut Drawn, chat: &CliChatPane) -> Result<String> {
    shows(drawn, chat, "the CLI to say its conversation", |line| {
        line.starts_with(IN_CONVERSATION)
    })?;
    let text = text(drawn, chat);
    let line = text.lines().find_map(|line| line.strip_prefix(IN_CONVERSATION));
    line.map(|line| line.trim().to_owned()).ok_or_else(|| "no conversation was said".into())
}

/// Says `words` to the CLI of `chat` as a person types them, and draws until it said it heard.
fn say(drawn: &mut Drawn, chat: &CliChatPane, words: &str) -> Result<()> {
    let view = view(drawn, chat).ok_or("the chat's terminal isn't drawn")?;
    let window = drawn.window;
    (drawn.cx)
        .update_window(window, |_, window, cx| window.focus(&view.focus_handle(cx), cx))
        .map_err(|error| error.to_string())?;
    drawn.draw()?;
    type_line(drawn, words)?;
    let heard = format!("You said: {words}");
    shows(drawn, chat, "the CLI to hear it", |line| line.starts_with(&heard))
}
