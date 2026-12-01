//! The Chat settings page's sections for the providers' own CLIs (`docs/chat.md`): where each
//! provider's chats run, the command a chat in its CLI starts, and what the person adds to it;
//! and the instructions Koyo adds to a chat's, to read and to switch off.

use gpui_kit::{Action, App, SharedString, Window};
use koyo_agent::protocol::cli::Setup;

use super::components::{MenuButton, PillButton, SettingRow, SettingsSection};
use super::field_dialog::{self, Field};
use super::native_switch::NativeSwitch;
use crate::providers::{self, KnownProvider};
use crate::settings::{
    self, ChatCli, ClearCliText, CliText, SetUpCli, chat_harness_menu, cli_effort_label,
    cli_effort_menu, cli_mode_label, cli_mode_menu, line, unset_or_custom, write_cli_text,
};

/// Opens the dialog that sets what the person writes for a provider's CLI.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct EditCliText(pub KnownProvider, pub CliText);

/// The most of one word of a launch command that the page shows: Koyo's list of its tools is
/// one word many lines long.
const WORD_SHOWN: usize = 48;

/// `command` as one line to read, each of its words cut to `WORD_SHOWN` characters.
fn shown(command: &[String]) -> String {
    let cut = |word: &String| match word.char_indices().nth(WORD_SHOWN) {
        Some((end, _)) => format!("{}…", &word[..end]),
        None => word.clone(),
    };
    line(&command.iter().map(cut).collect::<Vec<_>>())
}

/// A section for each provider the host says has a CLI its chats can run in, then Koyo's
/// instructions for the providers shown.
pub fn sections(cx: &App) -> Vec<SettingsSection> {
    let gemini = settings::get(cx).gemini_enabled;
    let shown: Vec<KnownProvider> = (KnownProvider::ALL.into_iter())
        .filter(|provider| providers::is_enabled(provider.id(), gemini))
        .collect();
    (shown.iter())
        .filter_map(|provider| cli(*provider, cx))
        .chain([instructions(&shown, cx)])
        .collect()
}

/// A row for `text` of `provider`'s CLI: what's written, or `unset`, and a menu that clears it
/// or opens its dialog.
fn text_row(
    provider: KnownProvider,
    text: CliText,
    (title, unset, description): (&'static str, &'static str, &'static str),
    chat: &ChatCli,
) -> SettingRow {
    let is = chat.written(text);
    let label: SharedString = if is.is_empty() { unset.into() } else { is.into() };
    let id = SharedString::from(format!("cli-{}-{text:?}", provider.id()));
    SettingRow::new(title)
        .description(description)
        .control(MenuButton::new(id, label, move |cx| {
            let set = !settings::get(cx).chat_cli(provider).written(text).is_empty();
            let (clear, edit) = (ClearCliText(provider, text), EditCliText(provider, text));
            unset_or_custom(unset, set, Box::new(clear), Box::new(edit))
        }))
}

/// The section of `provider`'s own CLI, while the host says its chats can run in it.
fn cli(provider: KnownProvider, cx: &App) -> Option<SettingsSection> {
    let status = providers::status(provider, cx)?.cli.as_ref()?;
    let chat = settings::get(cx).chat_cli(provider);
    let id = |row: &str| SharedString::from(format!("cli-{}-{row}", provider.id()));
    let tools = match status.setup {
        None | Some(Setup::Done) => "A chat in it has Koyo's tools while they're on.",
        Some(Setup::Needed) => {
            "A chat in it has none of Koyo's tools until Koyo is set up in its CLI, below."
        }
    };
    let section = SettingsSection::new(format!("{} in its own CLI", provider.display_name()))
        .row(
            SettingRow::new("Chats run in")
                .description(format!(
                    "Where a new chat on {} opens: Koyo's chat, or its own CLI in a chat tab a \
                     terminal draws. {tools}",
                    provider.display_name()
                ))
                .control(MenuButton::new(id("runs-in"), chat.runs_in.label(), move |cx| {
                    chat_harness_menu(provider, settings::get(cx).chat_cli(provider).runs_in)
                })),
        )
        .row(SettingRow::new("Launch command").description(format!(
            "What a new chat in its CLI starts, Koyo's own arguments first and yours last, the \
             long ones cut short: {}",
            shown(&status.command)
        )))
        .row(text_row(
            provider,
            CliText::Model,
            ("Model", "The CLI's own", "The model its CLI starts on."),
            &chat,
        ))
        .row(
            SettingRow::new("Effort")
                .description("How hard the agent works in its CLI.")
                .control(MenuButton::new(id("effort"), cli_effort_label(chat.cli.effort), {
                    move |cx| cli_effort_menu(provider, settings::get(cx).chat_cli(provider).cli.effort)
                })),
        )
        .row(
            SettingRow::new("Permissions")
                .description("What the agent may do in its CLI without asking.")
                .control(MenuButton::new(id("mode"), cli_mode_label(chat.cli.mode), {
                    move |cx| cli_mode_menu(provider, settings::get(cx).chat_cli(provider).cli.mode)
                })),
        )
        .row(text_row(
            provider,
            CliText::Arguments,
            (
                "Arguments",
                "None",
                "Your own arguments, added after Koyo's. Your own --append-system-prompt adds \
                 to Koyo's instructions.",
            ),
            &chat,
        ))
        .row(text_row(
            provider,
            CliText::Environment,
            (
                "Environment",
                "None",
                "Variables its CLI starts with, over your login shell's.",
            ),
            &chat,
        ));
    Some(section.rows(status.setup.map(|setup| setup_row(provider, setup, id("setup")))))
}

/// The row of the setup step of `provider`'s CLI, which takes Koyo's tools and instructions
/// only from what's installed in it: how it stands, and a button that sets Koyo up or takes
/// it out.
fn setup_row(provider: KnownProvider, setup: Setup, id: SharedString) -> SettingRow {
    let name = provider.display_name();
    let (stands, button) = match setup {
        Setup::Needed => (
            format!(
                "Not set up: a chat in its CLI has neither Koyo's tools nor its instructions. \
                 Setting up installs Koyo in {name}'s CLI, with the CLI's own command."
            ),
            "Set Up",
        ),
        Setup::Done => (
            format!(
                "Koyo is installed in {name}'s CLI: a chat in it has Koyo's tools while they're \
                 on, and Koyo's instructions. Remove takes it out."
            ),
            "Remove",
        ),
    };
    let on = setup == Setup::Needed;
    SettingRow::new("Koyo in its CLI")
        .description(format!(
            "{stands} It's there in every session of its CLI, and does nothing in one that \
             isn't a chat of Koyo's."
        ))
        .control(PillButton::new(id, button).on_click(move |_, window, cx| {
            window.dispatch_action(Box::new(SetUpCli(provider, on)), cx);
        }))
}

/// Koyo's instructions: their switch, and their words on each of the providers `shown`, in
/// Koyo's chat and in the provider's own CLI, as the host says them.
fn instructions(shown: &[KnownProvider], cx: &App) -> SettingsSection {
    let section = SettingsSection::new("Koyo's instructions").row(
        SettingRow::new("Add Koyo's instructions")
            .description(
                "Koyo adds a few words of its own to a chat's instructions: how its replies are \
                 shown, how to use its tools, how to keep the plan. You can read them here and \
                 switch them off, not change them. To add your own for a provider's CLI, put \
                 --append-system-prompt in its arguments. Chats follow a change from the next \
                 time they start.",
            )
            .control(NativeSwitch::new(
                "chat-instructions",
                |settings| settings.chat_instructions,
                |settings, on| settings.chat_instructions = on,
            )),
    );
    let said = shown.iter().flat_map(|provider| {
        let name = provider.display_name();
        let status = providers::status(*provider, cx);
        let hosted = status.and_then(|status| status.instructions.clone());
        let in_cli = status.and_then(|status| status.cli.as_ref()?.instructions.clone());
        let row = |title: String, words: Option<String>| {
            words.map(|words| SettingRow::new(title).description(words))
        };
        [
            row(format!("In Koyo's chat on {name}"), hosted),
            row(format!("In {name}'s own CLI"), in_cli),
        ]
    });
    section.rows(said.flatten())
}

/// Asks for `text` of `provider`'s CLI.
pub fn edit_cli_text(provider: KnownProvider, text: CliText, window: &mut Window, cx: &mut App) {
    let (title, note, placeholder) = match text {
        CliText::Model => (
            "Model",
            "The model its CLI starts on, as the CLI names it. Leave it empty for the CLI's own.",
            "e.g. opus",
        ),
        CliText::Arguments => (
            "Arguments",
            "Your own arguments, as you'd type them after the command. They go after Koyo's.",
            "e.g. --append-system-prompt \"Answer in Portuguese.\"",
        ),
        CliText::Environment => (
            "Environment",
            "Variables its CLI starts with, each as NAME=value.",
            "e.g. ANTHROPIC_BASE_URL=https://gateway.example.com",
        ),
    };
    let field = Field {
        ids: ["cli-text-cancel", "cli-text-save"],
        title,
        note: note.into(),
        placeholder: Some(placeholder),
        value: settings::get(cx).chat_cli(provider).written(text),
        save: Box::new(move |value, cx| write_cli_text(provider, text, value, cx)),
    };
    field_dialog::open(field, window, cx);
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use koyo_agent::protocol::cli::CliStatus;
    use koyo_agent::protocol::methods::{ProviderCapabilities, ProviderState, ProviderStatus};

    use super::*;
    use crate::test_support::init_settings;

    /// What the host says of `provider`: what Koyo adds to its chats, and its own CLI if its
    /// chats can run in one.
    fn said(provider: KnownProvider, cli: Option<CliStatus>) -> ProviderStatus {
        ProviderStatus {
            provider: provider.id().to_owned(),
            name: provider.display_name().to_owned(),
            state: ProviderState::Ready,
            executable: None,
            version: None,
            account: None,
            message: None,
            capabilities: ProviderCapabilities::all(),
            auth_method: None,
            install_command: None,
            sign_in_command: None,
            instructions: Some("Koyo shows your replies as Markdown.".into()),
            cli,
        }
    }

    #[test]
    fn a_launch_command_is_shown_with_its_long_words_cut_short() {
        let tools = format!("--allowedTools={}", "mcp__koyo__app_status,".repeat(30));
        let command = ["/bin/claude".to_owned(), tools, "--plugin-dir".to_owned()];
        let cut = "--allowedTools=mcp__koyo__app_status,mcp__koyo__…";
        assert_eq!(shown(&command), format!("/bin/claude {cut} --plugin-dir"));
    }

    #[gpui_kit::test]
    fn a_provider_has_its_section_once_the_host_says_its_chats_can_run_in_its_cli(
        cx: &mut TestAppContext,
    ) {
        cx.update(init_settings);
        let titles = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let sections = sections(cx);
                let rows: Vec<Vec<String>> = (sections.iter())
                    .map(|section| section.titles().into_iter().map(str::to_owned).collect())
                    .collect();
                rows
            })
        };
        assert_eq!(titles(cx), [["Add Koyo's instructions"]]);
        let cli = CliStatus {
            command: vec!["/bin/claude".into(), "--plugin-dir".into(), "/host/plugin".into()],
            setup: None,
            instructions: Some("Koyo's own tools drive the window.".into()),
        };
        let agy = CliStatus {
            command: vec!["/bin/agy".into()],
            setup: Some(Setup::Needed),
            instructions: None,
        };
        let statuses = vec![
            said(KnownProvider::Claude, Some(cli)),
            said(KnownProvider::Antigravity, Some(agy)),
            said(KnownProvider::Gemini, None),
        ];
        cx.update(|cx| providers::statuses_heard(statuses, cx));
        let rows = [
            "Chats run in",
            "Launch command",
            "Model",
            "Effort",
            "Permissions",
            "Arguments",
            "Environment",
        ];
        let instructions = [
            "Add Koyo's instructions",
            "In Koyo's chat on Claude Code",
            "In Claude Code's own CLI",
            "In Koyo's chat on Google Antigravity",
        ];
        let with_setup = [rows.as_slice(), &["Koyo in its CLI"]].concat();
        assert_eq!(titles(cx), [rows.to_vec(), with_setup, instructions.to_vec()]);
    }
}
