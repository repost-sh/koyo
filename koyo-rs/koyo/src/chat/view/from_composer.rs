//! What a chat tab hears from its composer: a send, a new thread, a picture, a provider change,
//! or a setup command to run in a terminal of the checkout.

use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::{Context, Window};

use super::super::composer::ComposerEvent;
use super::{ChatView, ChatViewEvent};
use crate::settings::ProjectScript;

impl ChatView {
    pub(super) fn composer_said(
        &mut self,
        event: &ComposerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ComposerEvent::Sent => {
                if let Some(shown) = self.showing() {
                    shown
                        .scroller
                        .update(cx, MessageScrollerState::scroll_to_end);
                }
            }
            ComposerEvent::Created(thread, id) => {
                self.show(thread.clone(), None, window, cx);
                cx.emit(ChatViewEvent::Created(id.clone()));
            }
            ComposerEvent::PictureClicked(file) => {
                self.open_picture(super::picture::Album::Draft, file.clone(), window, cx);
                return;
            }
            ComposerEvent::ProviderChanged(provider) => {
                cx.emit(ChatViewEvent::ProviderChanged(provider.clone()));
                return;
            }
            ComposerEvent::RunCommand {
                name,
                command,
                folder,
            } => {
                let script = ProjectScript {
                    name: name.clone(),
                    command: command.clone(),
                };
                cx.emit(ChatViewEvent::RunScript {
                    script,
                    folder: folder.clone(),
                });
                return;
            }
        }
        cx.notify();
    }
}
