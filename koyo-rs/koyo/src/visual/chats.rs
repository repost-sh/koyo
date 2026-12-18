//! A check's chats: started on the fake provider in a checkout of any host, and said to.

use std::path::Path;

use gpui_kit::Entity;
use koyo_agent::ids::ThreadId;
use koyo_agent::methods::Delivery;
use koyo_agent::model::Prompt;

use super::{Drawn, HOST_PATIENCE, Result, prompt};
use crate::chat::Chats;
use crate::chat::chosen::Settings;
use crate::place::{HostId, Seat};

impl Drawn {
    /// Starts a chat in `root` on the fake provider, says `said` in it and shows its tab: its id,
    /// once the host took what was said. What the provider says back is still to come.
    pub fn chat_saying(&mut self, root: &Path, said: &str) -> Result<ThreadId> {
        self.chat_sending(root, prompt(said))
    }

    /// [`Self::chat_saying`], with `prompt` what's sent, attachments and all.
    pub fn chat_sending(&mut self, root: &Path, prompt: Prompt) -> Result<ThreadId> {
        self.chat_sending_on(&Seat::here(root), prompt)
    }

    /// [`Self::chat_sending`] in the checkout `at`, on its host.
    pub fn chat_sending_on(&mut self, at: &Seat, prompt: Prompt) -> Result<ThreadId> {
        if std::env::var_os("KOYO_AGENT_PROVIDER").is_none_or(|provider| provider != "fake") {
            return Err("set KOYO_AGENT_PROVIDER=fake, so the chat doesn't go to Claude".into());
        }
        let shell = self.shell.clone();
        let chats = self.chats_on(&at.host)?;
        let made = self.cx.update(|cx| {
            chats.update(cx, |chats, cx| {
                let mut params = Settings::default().to_create(&at.path);
                params.provider = None;
                chats.create(params, cx)
            })
        });
        let mut thread = None;
        self.finish(HOST_PATIENCE, async { thread = Some(made.await) })?;
        let made = thread
            .ok_or("the chat wasn't started")?
            .map_err(|error| format!("the chat wouldn't start: {error}"))?;
        let id = made.id;
        let provider = made.provider;
        self.send_on(&at.host, &id, prompt)?;
        self.cx.update(|cx| {
            shell.update(cx, |shell, cx| {
                (shell.shared).update(cx, |shared, cx| {
                    shared.add_chat(at, id.clone(), &provider, true, cx);
                });
            });
        });
        Ok(id)
    }

    /// The chats of `host`, while the window knows it.
    fn chats_on(&mut self, host: &HostId) -> Result<Entity<Chats>> {
        let shell = self.shell.clone();
        let chats = (self.cx).read(|cx| shell.read(cx).shared.read(cx).chat_tabs.of(host).cloned());
        chats.ok_or_else(|| format!("the window has no chats of {host:?}"))
    }

    /// Says `prompt` in this machine's chat `id`, once the host took it.
    pub fn send(&mut self, id: &ThreadId, prompt: Prompt) -> Result<()> {
        self.send_on(&HostId::This, id, prompt)
    }

    /// Says `prompt` in `host`'s chat `id`, once the host took it.
    pub fn send_on(&mut self, host: &HostId, id: &ThreadId, prompt: Prompt) -> Result<()> {
        let chats = self.chats_on(host)?;
        let sent = self
            .cx
            .read(|cx| chats.read(cx).send(id, prompt, Delivery::Auto));
        let mut taken = None;
        self.finish(HOST_PATIENCE, async { taken = Some(sent.await) })?;
        taken
            .ok_or("nothing was said")?
            .map_err(|error| format!("the chat wouldn't take it: {error}"))?;
        Ok(())
    }
}
