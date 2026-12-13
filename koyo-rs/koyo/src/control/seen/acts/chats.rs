//! Chats as a caller sees them: listed, read, asked what they can run with, opened, made, told
//! things, changed and stopped, each through the host its chat or its worktree is on, found
//! again by its id or its seat before each act.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use futures::future::OptionFuture;
use gpui_kit::{App, Entity, Task};
use koyo_agent::client::ClientError;
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::methods::{Catalog, Delivery, Rows, Sent, UpdateParams};
use koyo_agent::protocol::model::{Effort, Mode, Prompt, Thread, ThreadSummary};
use koyo_app_control::ControlError;

use super::super::bounds::{self, Made};
use super::super::sight::outside;
use super::super::targets::{ChatAt, PaneAt, WorktreeAt, went};
use super::super::{Later, Seen, main_shell};
use crate::control::caller::Sight;
use koyo_agent::protocol::pipes::PipeParams;
use crate::chat::Chats;
use crate::chat::chosen::Settings;
use crate::chat::start::{Unstarted, start};
use crate::place::HostId;
use crate::settings;
use crate::shell::Shell;

/// Chats as `chat_list` reads them: each one's summary, latest first, and what each checkout's
/// chats can run with, asked once for each checkout.
pub(crate) struct ChatsRead {
    pub summaries: Vec<ThreadSummary>,
    pub catalogs: BTreeMap<(String, String), Task<Result<Catalog, ClientError>>>,
}

impl Seen<'_> {
    /// The chat `id`, of this machine's chats, or for a seat of its worktree's on its host. A
    /// subagent's isn't one: it's its parent's to run.
    pub fn chat(&self, id: &str) -> Result<ChatAt, ControlError> {
        let id = ThreadId(id.to_owned());
        let sight = self.sight();
        self.read(|shell, cx| {
            let host = sight.held().map_or(HostId::This, |held| held.seat.host);
            let chats = chats_on(shell, &host)?;
            let found = (chats.read(cx).summary(&id))
                .map(|summary| ChatAt::of(host, id.clone(), PathBuf::from(&summary.cwd)))
                .filter(|chat| chat.in_sight(sight));
            found.ok_or_else(|| match sight {
                Sight::Seat(_) => outside(format!("chat `{id}`")),
                Sight::Whole => ControlError::not_found(format!(
                    "No chat has the id `{id}`. `chat_list` lists them."
                )),
            })
        })
    }

    /// The chats of `worktree`, or of every worktree of this machine's, as `chat_list` lists
    /// them; a seat's every chat is its worktree's.
    pub fn chats(&mut self, worktree: Option<&WorktreeAt>) -> Result<ChatsRead, ControlError> {
        let sight = self.sight();
        let (chats, within) = self.read(|shell, _| match (worktree, sight.held()) {
            (None, None) => Ok((shell.chats().clone(), None)),
            (None, Some(held)) => Ok((chats_on(shell, &held.seat.host)?, Some(held.seat.path.clone()))),
            (Some(worktree), _) => {
                let seat = worktree.found(&shell.workspace, sight)?;
                Ok((chats_on(shell, &seat.host)?, Some(seat.path)))
            }
        })?;
        let summaries: Vec<ThreadSummary> = (chats.read(self.cx).latest_first(within.as_deref()))
            .into_iter()
            .cloned()
            .collect();
        let keys: BTreeSet<(String, String)> = (summaries.iter())
            .map(|summary| (summary.provider.clone(), summary.cwd.clone()))
            .collect();
        let catalogs = (keys.into_iter())
            .map(|(provider, cwd)| {
                let asking = chats.update(self.cx, |chats, cx| {
                    chats.ask_catalog(&provider, Path::new(&cwd), cx)
                });
                ((provider, cwd), asking)
            })
            .collect();
        Ok(ChatsRead {
            summaries,
            catalogs,
        })
    }

    /// What `chat` is, as this machine last heard.
    pub fn chat_summary(&self, chat: &ChatAt) -> Result<ThreadSummary, ControlError> {
        let sight = self.sight();
        self.read(|shell, cx| known(shell, (chat, sight), cx).map(|(_, summary)| summary))
    }

    /// What `chat`'s checkout's chats can run with, as its host says.
    pub fn chat_catalog(
        &mut self,
        chat: &ChatAt,
    ) -> Result<Task<Result<Catalog, ClientError>>, ControlError> {
        let sight = self.sight();
        let (chats, summary) = self.read(|shell, cx| known(shell, (chat, sight), cx))?;
        Ok(catalog_of(&chats, &summary, self.cx))
    }

    /// What `worktree`'s chats can run with on `provider`, as its host says.
    pub fn worktree_catalog(
        &mut self,
        worktree: &WorktreeAt,
        provider: &str,
    ) -> Result<Task<Result<Catalog, ClientError>>, ControlError> {
        let sight = self.sight();
        let (chats, seat) = self.read(|shell, _| {
            let seat = worktree.found(&shell.workspace, sight)?;
            Ok((chats_on(shell, &seat.host)?, seat))
        })?;
        Ok(chats.update(self.cx, |chats, cx| chats.ask_catalog(provider, &seat.path, cx)))
    }

    /// The latest `turns` turns of `chat`, read off the UI thread.
    pub fn history(
        &self,
        chat: &ChatAt,
        turns: u32,
    ) -> Result<Task<Result<Rows, ClientError>>, ControlError> {
        let sight = self.sight();
        let (chats, _) = self.read(|shell, cx| known(shell, (chat, sight), cx))?;
        Ok(chats.read(self.cx).history(chat.id(), None, turns, self.cx))
    }

    /// The mode of the chat whose agent calls, above which it gives no chat a mode: what it
    /// chose, or else what its checkout's chats get by the person's and the agent's settings;
    /// a chat whose mode Koyo can't tell counts as asking first. `None` for a caller that isn't
    /// a chat's agent.
    pub fn own_mode(&mut self) -> Option<impl Future<Output = Mode> + use<>> {
        let (host, id) = match &self.caller.sight {
            Sight::Whole => (HostId::This, ThreadId(self.caller.chat.clone()?)),
            Sight::Seat(held) => match &held.chat {
                PipeParams::Chat(id) => (held.seat.host, id.clone()),
                PipeParams::CliChat(_) => return None,
            },
        };
        let (_, shell) = main_shell(self.cx)?;
        let chats = shell.read(self.cx).chats_on(&host)?.clone();
        let summary = chats.read(self.cx).summary(&id).cloned();
        let chosen = (summary.as_ref())
            .map(Settings::of_summary)
            .unwrap_or_default();
        let asking = (summary.filter(|_| chosen.permission.is_none()))
            .map(|summary| catalog_of(&chats, &summary, self.cx));
        let asking = OptionFuture::from(asking);
        Some(async move {
            let default = (asking.await)
                .and_then(Result::ok)
                .and_then(|catalog| catalog.default_mode);
            chosen.mode_by(default)
        })
    }

    /// The effort new chats start at, as the person set it.
    pub fn chat_effort(&self) -> Effort {
        settings::get(self.cx).chat_effort
    }

    /// The provider a new chat runs on: `asked`, else the one the person set.
    pub fn chat_provider(&self, asked: Option<&str>) -> String {
        asked.map_or_else(
            || settings::get(self.cx).default_chat_provider.clone(),
            str::to_owned,
        )
    }

    /// Shows `chat`: the tab showing it already, or a new one on its checkout.
    pub fn open_chat(&mut self, chat: &ChatAt) -> Result<PaneAt, ControlError> {
        let sight = self.sight();
        self.change(|shell, _, cx| {
            if !chat.in_sight(sight) {
                return Err(went("The chat"));
            }
            let pane = shell.open_chat(*chat.host(), chat.id(), cx).ok_or_else(|| {
                ControlError::not_found(format!(
                    "No chat in a checkout Koyo lists has the id `{}`. `chat_list` lists them.",
                    chat.id()
                ))
            })?;
            Ok(PaneAt::of(pane))
        })
    }

    /// Shows `chat`, just made on `provider`, in a new tab on `worktree`: shown with the keyboard
    /// when `select`, the window following it.
    pub fn show_chat(
        &mut self,
        (worktree, chat): (&WorktreeAt, &ChatAt),
        provider: &str,
        select: bool,
    ) -> Result<PaneAt, ControlError> {
        let sight = self.sight();
        self.change(|shell, window, cx| {
            let seat = worktree.found(&shell.workspace, sight)?;
            let pane = shell
                .add_chat(&seat, chat.id().clone(), provider, select, cx)
                .ok_or_else(|| {
                    ControlError::not_found("The worktree went before its chat could show.")
                })?;
            if select {
                shell.follow_selection(window, cx);
            }
            Ok(PaneAt::of(pane))
        })
    }

    /// Says `prompt` to `chat`, to go as `delivery` says.
    pub fn send(
        &self,
        chat: &ChatAt,
        prompt: Prompt,
        delivery: Delivery,
    ) -> Result<impl Future<Output = Result<Sent, ClientError>> + use<>, ControlError> {
        let chats = self.read(|shell, _| acted_on(shell, (chat, self.sight())))?;
        Ok(chats.read(self.cx).send(chat.id(), prompt, delivery))
    }

    /// Asks `chat`'s host to change it as `params` say.
    pub fn change_chat(
        &self,
        chat: &ChatAt,
        params: UpdateParams,
    ) -> Result<impl Future<Output = Result<Thread, ClientError>> + use<>, ControlError> {
        let chats = self.read(|shell, _| acted_on(shell, (chat, self.sight())))?;
        Ok(chats.read(self.cx).change(params))
    }

    /// Asks what `chat` is running to stop.
    pub fn stop_chat(&mut self, chat: &ChatAt) -> Result<(), ControlError> {
        let sight = self.sight();
        let (chats, _) = self.read(|shell, cx| known(shell, (chat, sight), cx))?;
        chats.update(self.cx, |chats, cx| chats.stop(chat.id(), cx));
        Ok(())
    }
}

impl Later {
    /// Starts a chat on `provider` in `worktree`, on its host, running with what `choose` makes
    /// of the host's catalog there: the chat made, that catalog, and the chat as a target. A
    /// seat starts so many, each counted from its making.
    pub async fn start_chat<E>(
        &mut self,
        (worktree, provider): (&WorktreeAt, &str),
        choose: impl FnOnce(&Catalog) -> Result<Settings, E>,
    ) -> Result<Result<(ChatAt, Thread, Catalog), Unstarted<E>>, ControlError> {
        let held = self.caller.sight.held().map(|held| held.seat.clone());
        let (chats, seat, reserved) = self.update(|seen| {
            let sight = seen.sight();
            let (chats, seat) = seen.read(|shell, _| {
                let seat = worktree.found(&shell.workspace, sight)?;
                Ok((chats_on(shell, &seat.host)?, seat))
            })?;
            let reserved = (held.as_ref())
                .map(|held| bounds::reserve(held, Made::Chat, seen.cx))
                .transpose()?;
            Ok::<_, ControlError>((chats, seat, reserved))
        })?;
        let started = start(&chats, (provider, &seat.path), choose, None, &mut self.cx).await;
        if let Some(reserved) = reserved {
            self.update(|seen| match &started {
                Ok((thread, _)) => reserved.made(thread.id.0.clone(), seen.cx),
                Err(_) => reserved.failed(seen.cx),
            });
        }
        Ok(started.map(|(thread, catalog)| {
            (ChatAt::of(seat.host, thread.id.clone(), seat.path.clone()), thread, catalog)
        }))
    }
}

/// `host`'s chats, which a worktree there has.
fn chats_on(shell: &Shell, host: &HostId) -> Result<Entity<Chats>, ControlError> {
    (shell.chats_on(host).cloned())
        .ok_or_else(|| ControlError::not_found("Koyo doesn't reach that worktree's host's chats."))
}

/// `chat`'s host's chats, to act on it, while it's in `sight`: whether the host has it is the
/// host's to say, as a chat just made may not be listed yet.
fn acted_on(shell: &Shell, (chat, sight): (&ChatAt, &Sight)) -> Result<Entity<Chats>, ControlError> {
    if !chat.in_sight(sight) {
        return Err(went("The chat"));
    }
    chats_on(shell, chat.host())
}

/// `chat`'s host's chats, and what they know of it, while it's one of them in `sight`.
fn known(
    shell: &Shell,
    (chat, sight): (&ChatAt, &Sight),
    cx: &App,
) -> Result<(Entity<Chats>, ThreadSummary), ControlError> {
    let chats = chats_on(shell, chat.host())?;
    let summary = (chats.read(cx).summary(chat.id()).cloned()).filter(|_| chat.in_sight(sight));
    let summary = summary.ok_or_else(|| went("The chat"))?;
    Ok((chats, summary))
}

/// What `summary`'s checkout's chats can run with, as the host says.
fn catalog_of(
    chats: &Entity<Chats>,
    summary: &ThreadSummary,
    cx: &mut App,
) -> Task<Result<Catalog, ClientError>> {
    chats.update(cx, |chats, cx| {
        chats.ask_catalog(&summary.provider, Path::new(&summary.cwd), cx)
    })
}
