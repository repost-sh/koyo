//! Banners shown above the composer (`docs/chat.md` O2): provider setup instructions when the
//! active provider is missing, signed out, or failing, plus send/connection error notices. What
//! installs a provider or signs in to it is the host's to say, as it runs on its machine.

use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, ClipboardItem, Context, Div, InteractiveElement as _,
    IntoElement as _, ParentElement as _, SharedString, Styled as _, div, px,
};
use koyo_agent::protocol::methods::{ProviderState, ProviderStatus};

use super::ChatComposer;
use crate::chat::{Chats, Connection};
use crate::providers;
use crate::shell::glass;
use crate::theme::Palette;

/// Precomputed setup banner content cached on [`ChatComposer`] so `render()` reads no host entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SetupNote {
    heading: SharedString,
    detail: Option<SharedString>,
    command: Option<SharedString>,
    /// Where the command runs: "Run this in a terminal on {host}" (`docs/remote.md` 7.7).
    host: SharedString,
}

impl SetupNote {
    /// The note for `provider` as the host called `host` says it stands, `status`.
    pub(super) fn of(provider: &str, status: Option<&ProviderStatus>, host: &str) -> Option<Self> {
        let status = status?;
        let name = if status.name.is_empty() {
            providers::display_name(provider)
        } else {
            status.name.as_str()
        };
        let (heading, command) = match status.state {
            ProviderState::Ready => return None,
            ProviderState::Missing => (
                format!("{name} isn't installed"),
                status.install_command.clone(),
            ),
            ProviderState::SignedOut => (
                format!("Sign in to {name}"),
                status.sign_in_command.clone(),
            ),
            ProviderState::Error => (format!("{name} isn't ready"), None),
        };
        let detail = status
            .message
            .as_deref()
            .filter(|message| !message.is_empty())
            .map(|message| SharedString::from(message.to_owned()));
        Some(Self {
            heading: heading.into(),
            detail,
            command: command.map(SharedString::from),
            host: format!("Run this in a terminal on {host}:").into(),
        })
    }
}

#[cfg(feature = "visual-check")]
impl SetupNote {
    /// What the banner says, a line each, as it shows them.
    pub(super) fn words(&self) -> Vec<String> {
        let mut words = vec![self.heading.to_string()];
        words.extend(self.detail.iter().map(ToString::to_string));
        if let Some(command) = &self.command {
            words.push(self.host.to_string());
            words.push(command.to_string());
        }
        words
    }
}

fn command_box(command: &SharedString, p: Palette, cx: &Context<ChatComposer>) -> Div {
    let copied = command.to_string();
    let copy = glass("chat-provider-command-copy", p.text, cx)
        .small()
        .label("Copy")
        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        }));
    div()
        .flex()
        .items_center()
        .gap_2()
        .pl_3()
        .pr(px(6.))
        .py(px(6.))
        .rounded(px(8.))
        .bg(p.sunken)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .font_family(p.mono)
                .child(command.clone()),
        )
        .child(copy)
}

impl ChatComposer {
    /// Setup banner when the active provider is missing, signed out, or in error.
    pub(super) fn provider_setup_note(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        let note = self.setup_note.as_ref()?;
        let again = glass("chat-provider-check-again", p.text, cx)
            .small()
            .label("Check again")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.chats
                    .update(cx, |chats, cx| chats.ask_for_provider(true, cx));
            }));
        Some(
            div()
                .pb_3()
                .flex()
                .flex_col()
                .gap_2()
                .text_sm()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_color(p.text).child(note.heading.clone()))
                        .child(again),
                )
                .when_some(note.detail.clone(), |col, detail| {
                    col.child(div().text_xs().text_color(p.muted).child(detail))
                })
                .when_some(note.command.as_ref(), |col, command| {
                    (col.child(div().text_xs().text_color(p.muted).child(note.host.clone())))
                        .child(command_box(command, p, cx))
                }),
        )
    }

    /// What's in the way, as the note says it, and whether it offers to restart the chats.
    pub(super) fn note_text(&self) -> Option<(SharedString, bool)> {
        Some(match (&self.error, &self.failed, &self.connection) {
            (Some(error), _, _) => (error.clone(), false),
            (None, Some(failed), _) => (failed.clone(), false),
            (None, None, Connection::Failed(why)) => (why.clone(), false),
            (None, None, Connection::OtherBuild) => (
                "Chats are running on another build of Koyo. Restart them to use this one; \
                 running turns stop."
                    .into(),
                true,
            ),
            _ => return None,
        })
    }

    /// What's in the way: why the last send failed, why the chat can't be shown, or how things
    /// are with the host.
    pub(super) fn note(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (text, restart) = self.note_text()?;
        let row = div()
            .pb_2()
            .flex()
            .items_center()
            .gap_2()
            .text_sm()
            .text_color(p.danger)
            .debug_selector(|| "chat-note".to_owned())
            .child(div().min_w_0().child(text))
            .when(restart, |row| {
                row.child(
                    glass("chat-restart-host", p.text, cx)
                        .small()
                        .label("Restart chats")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.chats.update(cx, Chats::replace_host);
                        })),
                )
            });
        Some(row.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use koyo_agent::protocol::methods::{ProviderState, ProviderStatus};

    use super::SetupNote;

    fn status(state: ProviderState, install: Option<&str>, sign_in: Option<&str>) -> ProviderStatus {
        ProviderStatus {
            provider: "claude".into(),
            name: "Claude Code".into(),
            state,
            executable: None,
            version: None,
            account: None,
            message: None,
            auth_method: None,
            install_command: install.map(str::to_owned),
            sign_in_command: sign_in.map(str::to_owned),
            chat_view: None,
            cli: None,
        }
    }

    fn command(status: &ProviderStatus) -> Option<String> {
        let note = SetupNote::of("claude", Some(status), "This Mac")?;
        note.command.map(|command| command.to_string())
    }

    #[test]
    fn the_command_to_run_is_the_hosts_as_it_knows_its_machine() {
        let missing = status(ProviderState::Missing, Some("brew install claude"), None);
        assert_eq!(command(&missing).as_deref(), Some("brew install claude"));
        let signed_out = status(ProviderState::SignedOut, None, Some("claude /login"));
        assert_eq!(command(&signed_out).as_deref(), Some("claude /login"));
    }

    #[test]
    fn where_the_host_names_no_command_none_is_made_up() {
        assert_eq!(command(&status(ProviderState::Missing, None, None)), None);
        assert_eq!(command(&status(ProviderState::SignedOut, None, None)), None);
        let signed_out = status(ProviderState::SignedOut, None, None);
        let note = SetupNote::of("claude", Some(&signed_out), "This Mac");
        assert_eq!(note.map(|note| note.heading.to_string()).as_deref(), Some("Sign in to Claude Code"));
    }
}
