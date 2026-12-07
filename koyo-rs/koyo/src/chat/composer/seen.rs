//! What the lane check reads of the composer, as it shows it, and the choice of provider it makes
//! in it, as the provider menu does (`visual::lane`).

use gpui_kit::{App, Context, Window};
use koyo_agent::protocol::ids::ThreadId;

use super::ChatComposer;
use super::notes::SetupNote;

impl ChatComposer {
    /// The words over the composer: the banner for the provider and what's in the way.
    pub(in crate::chat) fn said(&self) -> Vec<String> {
        let mut words = (self.setup_note.as_ref()).map_or_else(Vec::new, SetupNote::words);
        words.extend(self.note_text().map(|(text, _)| text.to_string()));
        words
    }

    /// What's typed in it.
    pub(in crate::chat) fn typed(&self, cx: &App) -> String {
        self.text.read(cx).value().to_string()
    }

    /// The names of what's attached, once each is kept.
    pub(in crate::chat) fn attached(&self) -> Vec<String> {
        self.kept_attachments().map(|attachment| attachment.name.clone()).collect()
    }

    /// Whether a file it was given is still being taken in.
    pub(in crate::chat) fn still_attaching(&self) -> bool {
        self.attaching()
    }

    /// The chat it writes in, once it has one.
    pub(in crate::chat) fn chat(&self, cx: &App) -> Option<ThreadId> {
        Some(self.thread.as_ref()?.read(cx).id().clone())
    }

    /// Makes the chat, while it's new, one with `provider`, as the provider menu does.
    pub(in crate::chat) fn choose_provider(
        &mut self,
        provider: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_provider(provider, window, cx);
    }
}
