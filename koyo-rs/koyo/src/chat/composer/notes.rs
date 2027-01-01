//! Banners shown above the composer (`docs/chat.md` O2): provider setup instructions when the
//! active provider is missing, signed out, or failing, plus send/connection error notices. What
//! installs a provider or signs in to it is the host's to say, as it runs on its machine; why
//! Koyo couldn't put its copy of a harness on a host, the host's record of bringing it there
//! (`docs/hosts.md` 5.2).

use std::path::PathBuf;

use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, ClipboardItem, Context, Div, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, Styled as _, div, px,
};
use koyo_agent::methods::{ProviderState, ProviderStatus};
use koyo_daemon::harnesses::record::Bringing;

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
    /// What the terminal runs: `command`, with the folders Koyo looks in for the program on
    /// `PATH`, and the executable the host found when it named one.
    ran: Option<SharedString>,
    /// What the button that runs `command` in a terminal of the app says: "Sign in", or
    /// "Install" while the provider isn't there. Copy stays beside it.
    run: Option<SharedString>,
    /// Where the command runs: "Run this in a terminal on {host}" (`docs/remote.md` 7.7).
    host: SharedString,
}

impl SetupNote {
    /// The note for `provider` as the host called `host` says it stands, `status`. Missing on a
    /// host that's `bringing` Koyo's copy of it there and stopped, it says why, as the host's
    /// record has it, in place of what the host says of a copy it hasn't yet.
    pub(super) fn of(
        provider: &str,
        status: Option<&ProviderStatus>,
        host: &str,
        bringing: Option<&Bringing>,
    ) -> Option<Self> {
        let status = status?;
        let name = if status.name.is_empty() {
            providers::display_name(provider)
        } else {
            status.name.as_str()
        };
        let stopped = match bringing {
            Some(Bringing::Needs { program, .. }) => Some(format!(
                "Its installer needs {program}, which {host} doesn't have."
            )),
            Some(Bringing::Failed { to, error }) => Some(format!(
                "{name} {to} didn't install on {host}: {error}. Koyo tries again."
            )),
            Some(Bringing::Installing { .. }) | None => None,
        };
        let (heading, command, run) = match status.state {
            ProviderState::Ready => return None,
            ProviderState::Missing => (
                format!("{name} isn't installed"),
                status.install_command.clone(),
                status.install_command.as_ref().map(|_| "Install"),
            ),
            ProviderState::SignedOut => (
                format!("Sign in to {name}"),
                status.sign_in_command.clone(),
                status.sign_in_command.as_ref().map(|_| "Sign in"),
            ),
            ProviderState::Error => (format!("{name} isn't ready"), None, None),
        };
        let said = (status.message.as_deref()).filter(|message| !message.is_empty());
        let detail = match (status.state, stopped) {
            (ProviderState::Missing, Some(why)) => Some(SharedString::from(why)),
            _ => said.map(|message| SharedString::from(message.to_owned())),
        };
        let ran = command.as_ref().map(|command| {
            ran_in_terminal(
                provider,
                command,
                status.executable.as_deref(),
                status.state,
            )
        });
        Some(Self {
            heading: heading.into(),
            detail,
            command: command.map(SharedString::from),
            ran: ran.map(SharedString::from),
            run: run.map(SharedString::from),
            host: format!("Run this in a terminal on {host}:").into(),
        })
    }
}

#[cfg(any(test, feature = "visual-check"))]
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

fn command_box(
    command: &SharedString,
    ran: Option<&SharedString>,
    run: Option<&SharedString>,
    name: SharedString,
    folder: PathBuf,
    p: Palette,
    cx: &Context<ChatComposer>,
) -> Div {
    let copied = command.to_string();
    let copy = glass("chat-provider-command-copy", p.text, cx)
        .small()
        .label("Copy")
        .debug_selector(|| "chat-provider-command-copy".to_owned())
        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        }));
    let run = run.zip(ran).map(|(label, ran)| {
        let command = ran.to_string();
        glass("chat-provider-command-run", p.text, cx)
            .small()
            .label(label.clone())
            .debug_selector(|| "chat-provider-command-run".to_owned())
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(super::ComposerEvent::RunCommand {
                    name: name.to_string(),
                    command: command.clone(),
                    folder: folder.clone(),
                });
            }))
    });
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
        .children(run)
        .child(copy)
}

impl ChatComposer {
    /// Setup banner when the active provider is missing, signed out, or in error.
    pub(super) fn provider_setup_note(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        let note = self.setup_note.as_ref()?;
        let again = glass("chat-provider-check-again", p.text, cx)
            .small()
            .label("Check again")
            .debug_selector(|| "chat-provider-check-again".to_owned())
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
                    (col.child(div().text_xs().text_color(p.muted).child(note.host.clone()))).child(
                        command_box(
                            command,
                            note.ran.as_ref(),
                            note.run.as_ref(),
                            note.heading.clone(),
                            self.cwd.clone(),
                            p,
                            cx,
                        ),
                    )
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

/// The line the setup terminal runs: `PATH` starts with the folders Koyo looks in for
/// `provider`, then `command`, with the host's `executable` in place of the program's name
/// when it signed out and found one.
fn ran_in_terminal(
    provider: &str,
    command: &str,
    executable: Option<&str>,
    state: ProviderState,
) -> String {
    let program = match (state, executable.filter(|path| !path.is_empty())) {
        (ProviderState::SignedOut, Some(executable)) => signed_in_with(command, executable),
        _ => command.to_owned(),
    };
    format!("{} {program}", path_for(provider, executable))
}

/// `command` with its first word, the program's name, replaced by `executable`.
fn signed_in_with(command: &str, executable: &str) -> String {
    let quoted = crate::settings::line(&[executable.to_owned()]);
    match command.split_once(char::is_whitespace) {
        Some((_, rest)) if !rest.trim().is_empty() => format!("{quoted} {}", rest.trim()),
        _ => quoted,
    }
}

/// `PATH=` with the folders Koyo looks in for `provider` first, then the terminal's own.
fn path_for(provider: &str, executable: Option<&str>) -> String {
    let mut dirs = Vec::new();
    if let Some(dir) = executable.and_then(|path| PathBuf::from(path).parent().map(PathBuf::from))
        && !dir.as_os_str().is_empty()
    {
        dirs.push(crate::settings::line(&[dir.to_string_lossy().into_owned()]));
    }
    dirs.push("\"$HOME/.local/bin\"".to_owned());
    if provider == "grok" {
        dirs.push("\"${GROK_HOME:-$HOME/.grok}/bin\"".to_owned());
    }
    format!("PATH={}:\"$PATH\"", dirs.join(":"))
}

#[cfg(test)]
mod tests {
    use koyo_agent::methods::{ProviderState, ProviderStatus};
    use koyo_daemon::harnesses::record::Bringing;

    use super::SetupNote;

    fn status(
        state: ProviderState,
        install: Option<&str>,
        sign_in: Option<&str>,
    ) -> ProviderStatus {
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
        let note = SetupNote::of("claude", Some(status), "This Mac", None)?;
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
    fn a_setup_command_can_be_run_in_the_app_and_copied() {
        let missing = status(ProviderState::Missing, Some("curl install grok"), None);
        let note = SetupNote::of("grok", Some(&missing), "This Mac", None).unwrap();
        assert_eq!(note.command.as_deref(), Some("curl install grok"));
        assert_eq!(note.run.as_deref(), Some("Install"));
        let signed_out = status(ProviderState::SignedOut, None, Some("grok login"));
        let note = SetupNote::of("grok", Some(&signed_out), "This Mac", None).unwrap();
        assert_eq!(note.command.as_deref(), Some("grok login"));
        assert_eq!(note.run.as_deref(), Some("Sign in"));
        let without_command = status(ProviderState::SignedOut, None, None);
        let note = SetupNote::of("grok", Some(&without_command), "This Mac", None).unwrap();
        assert_eq!(note.run, None);
    }

    #[test]
    fn the_setup_terminal_finds_grok_where_koyo_found_it() {
        let mut signed_out = status(ProviderState::SignedOut, None, Some("grok login"));
        signed_out.executable = Some("/Users/ana/.local/bin/grok".into());
        let note = SetupNote::of("grok", Some(&signed_out), "This Mac", None).unwrap();
        assert_eq!(note.command.as_deref(), Some("grok login"));
        let ran = note.ran.as_deref().unwrap();
        assert!(ran.contains("/Users/ana/.local/bin/grok login"), "{ran}");
        assert!(ran.contains("$HOME/.local/bin"), "{ran}");
        assert!(ran.contains("${GROK_HOME:-$HOME/.grok}/bin"), "{ran}");
        let missing = status(ProviderState::Missing, Some("curl install grok"), None);
        let note = SetupNote::of("grok", Some(&missing), "This Mac", None).unwrap();
        let ran = note.ran.as_deref().unwrap();
        assert!(ran.ends_with("curl install grok"), "{ran}");
        assert!(ran.contains("$HOME/.local/bin"), "{ran}");
        assert!(ran.contains("${GROK_HOME:-$HOME/.grok}/bin"), "{ran}");
    }

    #[test]
    fn where_the_host_names_no_command_none_is_made_up() {
        assert_eq!(command(&status(ProviderState::Missing, None, None)), None);
        assert_eq!(command(&status(ProviderState::SignedOut, None, None)), None);
        let signed_out = status(ProviderState::SignedOut, None, None);
        let note = SetupNote::of("claude", Some(&signed_out), "This Mac", None);
        assert_eq!(
            note.map(|note| note.heading.to_string()).as_deref(),
            Some("Sign in to Claude Code")
        );
    }

    #[test]
    fn a_copy_a_host_couldnt_install_is_said_with_why_from_its_record_while_its_missing() {
        let mut missing = status(ProviderState::Missing, None, None);
        missing.name = "OpenCode".into();
        missing.message = Some(
            "Koyo puts OpenCode here itself, at the version on the Mac this \
                                host was added from."
                .into(),
        );
        let detail = |status: &ProviderStatus, bringing: Option<&Bringing>| {
            let note = SetupNote::of("opencode", Some(status), "buildbox", bringing)?;
            Some((note.heading.to_string(), note.detail?.to_string()))
        };
        let needs = Bringing::Needs {
            to: "2.4.3".to_owned(),
            program: "tar".to_owned(),
        };
        let failed = Bringing::Failed {
            to: "2.4.3".to_owned(),
            error: "it ended with exit status: 1".to_owned(),
        };
        let installing = Bringing::Installing {
            to: "2.4.3".to_owned(),
        };
        let heading = "OpenCode isn't installed".to_owned();
        assert_eq!(
            detail(&missing, Some(&needs)),
            Some((
                heading.clone(),
                "Its installer needs tar, which buildbox doesn't have.".to_owned()
            ))
        );
        assert_eq!(
            detail(&missing, Some(&failed)),
            Some((
                heading,
                "OpenCode 2.4.3 didn't install on buildbox: it ended with exit status: 1. Koyo \
                 tries again."
                    .to_owned()
            ))
        );
        let hosts_own = missing.message.clone();
        assert_eq!(
            detail(&missing, Some(&installing)).map(|(_, detail)| detail),
            hosts_own,
            "under way, what the host says of a copy it hasn't yet"
        );
        let ready = status(ProviderState::Ready, None, None);
        assert!(SetupNote::of("opencode", Some(&ready), "buildbox", Some(&failed)).is_none());
    }
}
