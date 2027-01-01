//! The Chat settings page's agents (`docs/chat.md` C15): one row for each, with the command
//! a chat on it starts as the person would type it, and where its chats run; folded under
//! it, where its program is and how its own CLI starts.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{App, ParentElement as _, SharedString, Styled as _, div, px};
use koyo_agent::cli::{CliStatus, Setup};
use koyo_agent::harness;
use koyo_agent::methods::ProviderStatus;

use super::components::{MenuButton, PillButton, SettingRow, SettingsSection};
use super::details::{DetailRow, InlineField, Segmented, chips};
use super::native_switch::NativeSwitch;
use crate::providers;
use crate::settings::{
    self, ChatCli, ClearCliArguments, CliText, Harness, RemoveCliArgument, ResetChatCli,
    SetChatHarness, SetDefaultChatProvider, SetUpCli, add_cli_arguments, antigravity_auth_label,
    antigravity_auth_menu, chat_mode_label, cli_effort_label, cli_effort_menu, cli_mode_label,
    cli_mode_menu, line, provider_path, provider_path_mut, write_cli_text,
};
use crate::theme::{self, Palette};

/// The agents, one row each: Gemini CLI's among them whether it's on or off, as its row
/// turns it on.
pub fn section(agents: &[ProviderStatus], cx: &App) -> SettingsSection {
    let rows = harness::Harness::ALL.map(|provider| agent(provider, status(provider, agents), cx));
    SettingsSection::new("Agents").rows(rows)
}

/// What a chat on an agent starts, as the person would type it: its program's name, then
/// what their settings add.
fn typed(program: &str, arguments: &[String]) -> String {
    let name = Path::new(program).file_name().map(|name| name.to_string_lossy().into_owned());
    let mut command = vec![name.unwrap_or_else(|| program.to_owned())];
    command.extend(arguments.iter().cloned());
    line(&command)
}

/// The line under `provider`'s name: the command of a chat in its own CLI, else its program,
/// else what the host says is in the way; nothing before the host has said.
fn under(status: Option<&ProviderStatus>) -> Option<String> {
    let status = status?;
    match (&status.cli, &status.executable) {
        (Some(cli), _) => Some(typed(&cli.program, &cli.arguments)),
        (None, Some(program)) => Some(typed(program, &[])),
        (None, None) => status.message.clone(),
    }
}

/// What names a part of `provider`'s row: its controls, and what's kept for them.
fn part_id(provider: harness::Harness, part: &str) -> SharedString {
    format!("agent-{}-{part}", provider.word()).into()
}

/// What this machine's host last said of `provider`, of all it said of its agents (`agents`).
pub(super) fn status(provider: harness::Harness, agents: &[ProviderStatus]) -> Option<&ProviderStatus> {
    agents.iter().find(|status| status.provider == provider.word())
}

/// `provider`'s row, as its host last said it stands (`status`).
fn agent(provider: harness::Harness, status: Option<&ProviderStatus>, cx: &App) -> SettingRow {
    let current = settings::get(cx);
    let chat = current.chat_cli(provider);
    let id = |part: &str| part_id(provider, part);
    let off = provider == harness::Harness::Gemini && !current.gemini_enabled;
    let mut row = SettingRow::new(provider.name())
        .mark(providers::icon(provider.word(), 20., cx))
        .disabled(off);
    if current.default_chat_provider == provider.word() {
        row = row.badge("Default");
    }
    if let Some(under) = under(status) {
        row = row.code(under);
    }
    if status.is_some_and(|status| status.chat_view.is_some() && status.cli.is_some()) {
        let pick = |runs_in| Box::new(SetChatHarness(provider, runs_in));
        row = row.control(
            Segmented::new(id("runs-in"))
                .segment("Chat", chat.runs_in == Harness::Koyo, pick(Harness::Koyo))
                .segment("CLI", chat.runs_in == Harness::Cli, pick(Harness::Cli)),
        );
    }
    if provider == harness::Harness::Gemini {
        row = row.control(NativeSwitch::new(
            "gemini-enabled",
            |settings| settings.gemini_enabled,
            |settings, on| settings.gemini_enabled = on,
        ));
    }
    row.control(MenuButton::glyph(id("more"), IconName::Ellipsis, move |cx| more(provider, cx)))
        .details(id("details"), details(provider, status, &chat, cx))
}

/// What can be done with `provider`'s row.
fn more(provider: harness::Harness, cx: &App) -> NativeMenu {
    let default = settings::get(cx).default_chat_provider == provider.word();
    let make_default = Box::new(SetDefaultChatProvider(provider.word().to_owned()));
    NativeMenu::new()
        .menu_with_check("Default for New Chats", default, make_default)
        .separator()
        .menu("Reset to Defaults", Box::new(ResetChatCli(provider)))
}

/// What's folded under `provider`'s row: where its program is, then how its own CLI starts
/// while the host says its chats can run in one.
fn details(
    provider: harness::Harness,
    status: Option<&ProviderStatus>,
    chat: &ChatCli,
    cx: &App,
) -> Vec<DetailRow> {
    let id = |part: &str| part_id(provider, part);
    let found = status.and_then(|status| status.executable.clone());
    let command = InlineField::new(
        id("command"),
        move |cx| provider_path(settings::get(cx), provider).unwrap_or_default().to_owned(),
        move |typed, cx| {
            save_path(typed, provider, cx);
            Ok(())
        },
    )
    .placeholder(found.unwrap_or_else(|| "Found by Koyo".to_owned()));
    let mut rows = vec![DetailRow::new("Command").under(command)];
    if provider == harness::Harness::Antigravity {
        let method = settings::get(cx).antigravity_auth_method;
        let menu = |cx: &App| antigravity_auth_menu(settings::get(cx).antigravity_auth_method);
        let button = MenuButton::new(id("sign-in"), antigravity_auth_label(method), menu);
        rows.push(DetailRow::new("Sign-in").beside(button));
        rows.push(
            DetailRow::new("Terminal sandbox")
                .beside(NativeSwitch::new(
                    "agent-antigravity-sandbox",
                    |settings| settings.antigravity_sandbox,
                    |settings, on| settings.antigravity_sandbox = on,
                )),
        );
    }
    if let Some(status) = status
        && let Some(cli) = &status.cli
    {
        rows.extend(own_cli(provider, (cli, status.chat_view.is_some()), chat, cx));
    }
    rows
}

/// How `provider`'s own CLI starts, as `chat` has it: what's set for it, of what it takes at
/// launch, what Koyo adds, and its setup step where it has one. `hosted` says its chats can run
/// in Koyo's chat view instead.
fn own_cli(
    provider: harness::Harness,
    (cli, hosted): (&CliStatus, bool),
    chat: &ChatCli,
    cx: &App,
) -> Vec<DetailRow> {
    let p = theme::palette(cx);
    let id = |part: &str| part_id(provider, part);
    let text = |part: &str, text: CliText| {
        InlineField::new(
            id(part),
            move |cx| settings::get(cx).chat_cli(provider).written(text),
            move |typed, cx| write_cli_text(provider, text, typed, cx),
        )
    };
    let mode = match (chat.cli.mode, settings::get(cx).chat_mode) {
        (Some(mode), _) => cli_mode_label(Some(mode)).to_owned(),
        (None, None) => cli_mode_label(None).to_owned(),
        (None, all) => format!("{} · {}", cli_mode_label(None), chat_mode_label(all)),
    };
    let add = InlineField::new(id("add-argument"), |_| String::new(), move |typed, cx| {
        add_cli_arguments(provider, typed, cx)
    })
    .placeholder("Add an argument")
    .width(180.);
    let arguments = chips(
        &id("argument"),
        &chat.cli.arguments,
        |at| Box::new(RemoveCliArgument(provider, at)),
        add,
        p,
    );
    let reset = PillButton::new(id("reset-arguments"), "Reset")
        .disabled(chat.cli.arguments.is_empty())
        .on_click(move |_, window, cx| {
            window.dispatch_action(Box::new(ClearCliArguments(provider)), cx);
        });
    let heading = if hosted {
        "When its chats run in its own CLI"
    } else {
        "Its chats run in its own CLI"
    };
    let mut rows = vec![DetailRow::heading(heading)];
    if cli.takes_choices {
        rows.extend([
            DetailRow::new("Model")
                .beside(text("model", CliText::Model).placeholder("The CLI's own").width(220.)),
            DetailRow::new("Effort").beside(MenuButton::new(
                id("effort"),
                cli_effort_label(chat.cli.effort),
                move |cx| {
                    cli_effort_menu(provider, settings::get(cx).chat_cli(provider).cli.effort)
                },
            )),
            DetailRow::new("Permissions").beside(MenuButton::new(id("mode"), mode, {
                move |cx| cli_mode_menu(provider, settings::get(cx).chat_cli(provider).cli.mode)
            })),
        ]);
    }
    rows.extend([
        DetailRow::new("Arguments").beside(reset).under(arguments),
        DetailRow::new("Environment")
            .under(text("environment", CliText::Environment).placeholder("NAME=value")),
    ]);
    if let Some(setup) = cli.setup {
        rows.push(setup_row(provider, setup, id("setup"), p));
    }
    if !cli.adds.is_empty() {
        let adds = div().flex().flex_wrap().gap_x(px(8.)).gap_y(px(2.));
        let adds = adds.font_family(p.mono).text_xs().text_color(p.muted);
        rows.push(DetailRow::new("Koyo adds").under(adds.children(options(&cli.adds))));
    }
    rows
}

/// The options among `arguments`, by their names alone: what Koyo adds, without the paths
/// and lists it gives them.
fn options(arguments: &[String]) -> Vec<SharedString> {
    (arguments.iter())
        .filter(|word| word.starts_with("--"))
        .filter_map(|word| word.split('=').next())
        .map(|option| option.to_owned().into())
        .collect()
}

/// The setup step of a CLI that takes Koyo's tools and instructions only from what's
/// installed in it: how it stands, and a button that sets Koyo up or takes it out.
fn setup_row(provider: harness::Harness, setup: Setup, id: SharedString, p: Palette) -> DetailRow {
    let (stands, button) = match setup {
        Setup::Needed => ("Not set up", "Set Up"),
        Setup::Done => ("Set up", "Remove"),
    };
    let on = setup == Setup::Needed;
    let button = PillButton::new(id, button).on_click(move |_, window, cx| {
        window.dispatch_action(Box::new(SetUpCli(provider, on)), cx);
    });
    DetailRow::new("Koyo's tools and instructions")
        .beside(div().text_sm().text_color(p.muted).child(stands))
        .beside(button)
}

/// Keeps `typed` as where `provider`'s program is; empty leaves finding it to Koyo. A path
/// with no program at it is the agent host's to say, under the agent's name.
fn save_path(typed: &str, provider: harness::Harness, cx: &mut App) {
    let path = (!typed.is_empty()).then(|| typed.to_owned());
    settings::update(cx, |settings| *provider_path_mut(settings, provider) = path);
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        AppContext as _, Context, IntoElement, Modifiers, Render, TestAppContext,
        VisualTestContext, Window, px, size,
    };

    use super::*;
    use crate::navigation::SettingsPage;
    use crate::test_support::{in_front, in_window, init_settings};

    /// The Chat page in a window of its own, its agents as `agents` says they stand.
    struct Page {
        agents: Vec<ProviderStatus>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(super::super::page(SettingsPage::Chat, &self.agents, cx))
        }
    }

    #[test]
    fn a_command_is_shown_as_typed_and_what_koyo_adds_by_its_options_names() {
        let arguments = ["--permission-mode".to_owned(), "auto".to_owned()];
        let command = typed("/Users/ana/.local/bin/claude", &arguments);
        assert_eq!(command, "claude --permission-mode auto");
        let tools = format!("--allowedTools={}", "mcp__koyo__app_status,".repeat(30));
        let adds = [tools, "--plugin-dir".to_owned(), "/host/plugin".to_owned()];
        assert_eq!(options(&adds), ["--allowedTools", "--plugin-dir"]);
    }

    #[gpui_kit::test]
    fn every_agent_has_its_row_and_what_the_host_says_under_its_name(cx: &mut TestAppContext) {
        cx.update(init_settings);
        let names = harness::Harness::ALL.map(harness::Harness::name);
        cx.update(|cx| assert_eq!(section(&[], cx).titles(), names));
        let cli = CliStatus {
            adds: vec!["--plugin-dir".into(), "/host/plugin".into()],
            arguments: vec!["--permission-mode".into(), "bypassPermissions".into()],
            ..crate::test_support::cli_said("/bin/claude")
        };
        let claude = crate::test_support::said(harness::Harness::Claude, Some(cli));
        let command = "claude --permission-mode bypassPermissions";
        assert_eq!(under(Some(&claude)).as_deref(), Some(command));
        let gemini = crate::test_support::said(harness::Harness::Gemini, None);
        assert_eq!(under(Some(&gemini)).as_deref(), Some("gemini"));
        assert_eq!(under(None), None);
    }

    #[gpui_kit::test]
    fn an_agents_own_arguments_are_typed_in_taken_out_one_by_one_and_reset(
        cx: &mut TestAppContext,
    ) {
        cx.update(crate::test_support::init);
        let cli = crate::test_support::cli_said("/bin/claude");
        let claude = harness::Harness::Claude;
        let said = crate::test_support::said(claude, Some(cli));
        let agents = vec![said];
        let (window, _) = in_window(size(px(900.), px(1700.)), cx, |_, cx| cx.new(|_| Page { agents }));
        in_front(window, true, cx);
        let cx = &mut VisualTestContext::from_window(window, cx);
        cx.run_until_parked();
        let press = |selector: &'static str, cx: &mut VisualTestContext| {
            let at = cx.debug_bounds(selector).unwrap().center();
            cx.simulate_click(at, Modifiers::none());
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        };
        let chat = |cx: &mut VisualTestContext| cx.read(|cx| settings::get(cx).chat_cli(claude));
        let arguments = |cx: &mut VisualTestContext| chat(cx).cli.arguments;
        press("agent-claude-details-opens", cx);
        press("agent-claude-add-argument", cx);
        cx.simulate_input("--verbose --add-dir '/my docs'");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(arguments(cx), ["--verbose", "--add-dir", "/my docs"]);
        press("agent-claude-argument-0", cx);
        assert_eq!(arguments(cx), ["--add-dir", "/my docs"]);
        press("agent-claude-add-argument", cx);
        cx.simulate_input("--name 'open");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(arguments(cx), ["--add-dir", "/my docs"], "what can't be read isn't kept");
        press("agent-claude-reset-arguments", cx);
        assert!(arguments(cx).is_empty());

        press("agent-claude-model", cx);
        cx.simulate_input("opus");
        press("agent-claude-environment", cx);
        assert_eq!(chat(cx).cli.model.as_deref(), Some("opus"), "leaving a field keeps it");
    }
}
