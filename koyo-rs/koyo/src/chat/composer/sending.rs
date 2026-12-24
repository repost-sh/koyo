//! Sending what's typed and what's attached: the composer clears at once, the files go up to the
//! host (`docs/remote.md` 6.4), and the message shows when the host says so. If it doesn't go it
//! all comes back, with why; once it has, the draft's copies of its files go.

use std::path::PathBuf;

use gpui_kit::{Context, Entity, Window};
use koyo_agent::client::ClientError;
use koyo_agent::ids::{MessageId, ThreadId};
use koyo_agent::methods::Delivery;
use koyo_agent::model::Prompt;
use koyo_agent::requests::{Decision, Response};

use super::asked::Asked;
use super::{ChatComposer, ComposerEvent};
use crate::blocking;
use crate::chat::drafts::{self, Drafted};
use crate::chat::thread::ChatThread;
use crate::chat::{attachments, host_files};
use crate::history;

/// A message on its way: as the host is told it, and the draft's files it attaches, which the
/// prompt names as the host has them once they've gone up.
pub(super) struct Sending {
    pub(super) prompt: Prompt,
    pub(super) attached: Vec<Drafted>,
}

/// What's sent of what's typed: all of it, as markdown, but the blank lines and spaces round it.
/// The first line keeps its indent, which can make it code.
pub(in crate::chat) fn sent(typed: &str) -> &str {
    let words = typed
        .find(|c: char| !c.is_whitespace())
        .unwrap_or(typed.len());
    let line = typed[..words].rfind('\n').map_or(0, |end| end + 1);
    typed[line..].trim_end()
}

impl ChatComposer {
    /// From now on what's sent goes to `thread`.
    pub(super) fn send_to_thread(
        &mut self,
        thread: Entity<ChatThread>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ready_catalogs.clear();
        self._subscriptions
            .push(cx.observe_in(&thread, window, |this, _, window, cx| {
                this.thread_changed(window, cx);
            }));
        self.thread = Some(thread);
        self.thread_changed(window, cx);
    }

    /// Whether what's typed answers what's asked, which takes only words: what's attached stays for
    /// the message after.
    fn typed_answers(&self) -> bool {
        match &self.asked {
            Asked::Approval { .. } => true,
            Asked::Question(drawer) => drawer.shown().is_some(),
            _ => false,
        }
    }

    /// Whether there's something to send, `typed` being what's typed.
    pub(super) fn can_send(&self, typed: &str) -> bool {
        let words = !typed.trim().is_empty();
        if self.going || self.closed().is_some() {
            false
        } else if self.typed_answers() {
            words
        } else {
            !self.attaching() && (words || !self.attached.is_empty())
        }
    }

    /// Sends what's typed and what's attached: a turn of its own, or steered into the one that's
    /// on (⌘Enter).
    pub(in crate::chat) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send_as(Delivery::Auto, window, cx);
    }

    /// Says `text`, as if it were typed and sent: the launcher's message to a new chat.
    pub(in crate::chat) fn say(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |composer, cx| {
            composer.set_value(text.to_owned(), window, cx);
        });
        self.send(window, cx);
    }

    /// Sends what's typed and what's attached, after the turn that's on, or as a turn of its own
    /// with none on: what Enter does.
    pub(super) fn queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send_as(Delivery::Queue, window, cx);
    }

    fn send_as(&mut self, delivery: Delivery, window: &mut Window, cx: &mut Context<Self>) {
        let text = sent(&self.text.read(cx).value()).to_owned();
        if !self.can_send(&text) {
            return;
        }
        self.text
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        self.error = None;
        cx.emit(ComposerEvent::Sent);
        cx.notify();
        match &self.asked {
            Asked::Approval { .. } => {
                let response = Response::Approval {
                    decision: Decision::Deny,
                    message: Some(text.clone()),
                };
                self.respond(response, Some(text), window, cx);
                return;
            }
            Asked::Question(drawer) if drawer.shown().is_some() => {
                self.next_question(Some(text), window, cx);
                return;
            }
            _ => {}
        }
        let attached = self.take_attached();
        if !text.is_empty() {
            let place = history::place_of(&self.worktree, cx);
            history::used(history::Kind::Prompt, &text, &place, cx);
        }
        self.settle_effort(cx);
        let message_id = (self.unsent.take())
            .filter(|unsent| unsent.prompt.text == text && unsent.attached == attached)
            .map_or_else(MessageId::fresh, |unsent| unsent.prompt.message_id);
        let prompt = Prompt {
            message_id,
            text,
            attachments: Vec::new(),
        };
        if let Some(folder) = self.attachments.clone().filter(|_| !attached.is_empty()) {
            self.upload(prompt, attached, folder, delivery, window, cx);
        } else {
            let sending = Sending {
                prompt,
                attached: Vec::new(),
            };
            self.deliver(sending, delivery, window, cx);
        }
    }

    /// Sends the files of `attached` the host hasn't, kept in the draft's `folder`, up to it, then
    /// `prompt` naming them all there. The next message waits meanwhile. They go up with every try,
    /// as a host that started again since the last has let go of what came then.
    fn upload(
        &mut self,
        prompt: Prompt,
        attached: Vec<Drafted>,
        folder: PathBuf,
        delivery: Delivery,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.going = true;
        let (client, files) = (self.chats.read(cx).client(), attached.clone());
        let uploaded = blocking::spawn(cx.background_executor(), move |may| {
            let client = client.ok_or(ClientError::Closed)?;
            host_files::upload(&client, &folder, &files, may)
        });
        cx.spawn_in(window, async move |this, cx| {
            let uploaded = uploaded.await;
            this.update_in(cx, |this, window, cx| {
                this.going = false;
                match uploaded {
                    Ok(attachments) => {
                        let prompt = Prompt {
                            attachments,
                            ..prompt
                        };
                        this.deliver(Sending { prompt, attached }, delivery, window, cx);
                    }
                    Err(error) => {
                        this.prompt_not_sent(Sending { prompt, attached }, &error, window, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Tells the chat `sending`, or makes the new chat it's the first message of.
    fn deliver(
        &mut self,
        sending: Sending,
        delivery: Delivery,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.thread {
            Some(thread) => {
                let id = thread.read(cx).id().clone();
                self.send_to(&id, sending, delivery, window, cx);
            }
            None => self.create_and_send(sending, window, cx),
        }
    }

    fn send_to(
        &mut self,
        id: &ThreadId,
        sending: Sending,
        delivery: Delivery,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(test)]
        self.sent_as.push(delivery);
        let sent = (self.chats.read(cx)).send(id, sending.prompt.clone(), delivery);
        let folder = self.attachments.clone();
        cx.spawn_in(window, async move |this, cx| match sent.await {
            Ok(_) => {
                cx.update(|_, cx| attachments::forget(folder, drafts::own(sending.attached), cx))
                    .ok();
            }
            Err(error) => {
                this.update_in(cx, |this, window, cx| {
                    this.prompt_not_sent(sending, &error, window, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// A new chat's first send: its thread is made, then opened, then told the message.
    fn create_and_send(&mut self, sending: Sending, window: &mut Window, cx: &mut Context<Self>) {
        self.going = true;
        let made = (self.chats).update(cx, |chats, cx| {
            chats.create(self.settings.to_create(&self.cwd), cx)
        });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            this.update_in(cx, |this, window, cx| {
                this.going = false;
                match made {
                    Ok(thread) => {
                        let id = thread.id;
                        let opened = this.chats.update(cx, |chats, cx| chats.thread(&id, cx));
                        this.send_to_thread(opened.clone(), window, cx);
                        this.draft_goes_to(&id, cx);
                        cx.emit(ComposerEvent::Created(opened, id.clone()));
                        this.send_to(&id, sending, Delivery::Auto, window, cx);
                    }
                    Err(error) => this.prompt_not_sent(sending, &error, window, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn prompt_not_sent(
        &mut self,
        sending: Sending,
        why: &ClientError,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.give_back_attached(sending.attached.clone());
        self.not_sent(&sending.prompt.text, why, window, cx);
        self.unsent = Some(sending);
    }

    pub(super) fn not_sent(
        &mut self,
        text: &str,
        why: &ClientError,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log::warn!("a message didn't go: {why}");
        self.error = Some(self.chats.read(cx).why(why, cx));
        self.give_back(text, window, cx);
        cx.notify();
    }

    /// What was typed comes back, unless something else has been typed since.
    pub(super) fn give_back(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |composer, cx| {
            if composer.value().is_empty() {
                composer.insert(text.to_owned(), window, cx);
            }
        });
    }
}
