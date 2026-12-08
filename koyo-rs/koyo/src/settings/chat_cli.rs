//! How a provider's chats run in its own CLI (`docs/chat.md`): whether they do, and how the
//! CLI starts. The agent host turns these into the CLI's own flags, after Koyo's: what the
//! person chose of its model, effort and mode as their preferences, which any device of theirs
//! may tell a host, and its arguments and environment as this machine's, which only this Koyo
//! writes for its own host (`docs/remote.md` 6.5).

use std::collections::BTreeMap;

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{Action, App, SharedString};
use koyo_agent::protocol::cli::{CliMachine, CliPreferences};
use koyo_agent::protocol::model::{Effort, Mode};
use koyo_agent::words::{effort_label, mode_label};
use koyo_daemon::harnesses;
use serde::{Deserialize, Serialize};

use super::{Settings, checked_menu, get, provider_path_mut, update};
use crate::providers::Shown as _;

/// Where a provider's chats run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Harness {
    /// In Koyo's chat view, run by the agent host.
    #[default]
    Koyo,
    /// In the provider's own CLI, in one of Koyo's terminals.
    Cli,
}

/// What the person set for one provider's chats: where they run, and how its own CLI starts
/// when they run in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatCli {
    pub runs_in: Harness,
    #[serde(flatten)]
    pub cli: CliSettings,
}

/// How a provider's own CLI starts. Each `None` leaves the choice to the CLI, but `mode`, which
/// then follows the mode of all chats; `arguments` go after Koyo's own, so a flag of the
/// person's wins where the CLI takes one value, and `environment` goes over the login shell's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CliSettings {
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub mode: Option<Mode>,
    pub arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
}

impl CliSettings {
    /// What the person chose of it, which the host hears from whichever device spoke last.
    pub fn preferences(&self) -> CliPreferences {
        CliPreferences {
            model: self.model.clone(),
            effort: self.effort,
            mode: self.mode,
        }
    }

    /// How this machine runs it, which only this Koyo writes for its own host.
    pub fn machine(&self) -> CliMachine {
        CliMachine {
            arguments: self.arguments.clone(),
            environment: self.environment.clone(),
        }
    }
}

/// What of a provider's CLI the person writes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliText {
    Model,
    Environment,
}

impl ChatCli {
    /// What `text` of its CLI is, as the person wrote it; empty when they wrote none.
    pub fn written(&self, text: CliText) -> String {
        match text {
            CliText::Model => self.cli.model.clone().unwrap_or_default(),
            CliText::Environment => variables_line(&self.cli.environment),
        }
    }

    /// Takes `value` as `text` of its CLI, or says why it can't be read.
    fn write(&mut self, text: CliText, value: &str) -> Result<(), &'static str> {
        match text {
            CliText::Model => self.cli.model = (!value.is_empty()).then(|| value.to_owned()),
            CliText::Environment => self.cli.environment = variables(value)?,
        }
        Ok(())
    }
}

/// Adds the words of `typed`, read as a command line's, to `provider`'s own arguments, or says
/// why they can't be read.
pub fn add_cli_arguments(
    provider: harnesses::Harness,
    typed: &str,
    cx: &mut App,
) -> Result<(), SharedString> {
    let more = words(typed)?;
    update(cx, |settings| settings.chat_cli_mut(provider).cli.arguments.extend(more));
    Ok(())
}

/// Keeps `value` as `text` of `provider`'s CLI, or says why it can't be read.
pub fn write_cli_text(
    provider: harnesses::Harness,
    text: CliText,
    value: &str,
    cx: &mut App,
) -> Result<(), SharedString> {
    let mut chat = get(cx).chat_cli(provider);
    chat.write(text, value)?;
    update(cx, |settings| *settings.chat_cli_mut(provider) = chat);
    Ok(())
}

impl Settings {
    /// Where a new chat runs: where the person's provider has its chats run, in Koyo's chat
    /// view unless they chose its CLI, and in its CLI for a provider without a chat view,
    /// whatever was chosen.
    pub fn new_chats_run_in(&self) -> Harness {
        let provider = self.default_chat_provider.parse::<harnesses::Harness>().ok();
        if provider.is_some_and(|provider| !provider.has_chat_view()) {
            return Harness::Cli;
        }
        let chat = self.chat_clis.get(&self.default_chat_provider);
        chat.map_or(Harness::Koyo, |chat| chat.runs_in)
    }

    /// What the person chose for each provider's own CLI, as a host hears it.
    pub fn cli_preferences(&self) -> BTreeMap<String, CliPreferences> {
        (self.chat_clis.iter())
            .map(|(provider, chat)| (provider.clone(), chat.cli.preferences()))
            .collect()
    }

    /// How this machine runs each provider's own CLI, as its own host reads it.
    pub fn cli_machine(&self) -> BTreeMap<String, CliMachine> {
        (self.chat_clis.iter())
            .map(|(provider, chat)| (provider.clone(), chat.cli.machine()))
            .collect()
    }
}

/// Sets where a provider's chats run, from its row in the Chat settings.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetChatHarness(pub harnesses::Harness, pub Harness);

/// Sets how hard a provider's own CLI works, or leaves it to the CLI.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetCliEffort(pub harnesses::Harness, pub Option<Effort>);

/// Sets what a provider's own CLI may do without asking, or has it follow all chats.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetCliMode(pub harnesses::Harness, pub Option<Mode>);

/// Sets Koyo up in a provider's own CLI, or takes it out, from the Chat settings' button. The
/// window's chats ask the agent host, which the settings can't reach.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetUpCli(pub harnesses::Harness, pub bool);

/// Takes one of a provider's own arguments out, by its place among them.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct RemoveCliArgument(pub harnesses::Harness, pub usize);

/// Puts everything set for a provider back as it comes: where its chats run, how its CLI
/// starts, and where its program is.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct ResetChatCli(pub harnesses::Harness);

/// Takes all of a provider's own arguments out, as Reset does.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct ClearCliArguments(pub harnesses::Harness);

pub(super) fn init(cx: &mut App) {
    cx.on_action(|RemoveCliArgument(provider, at): &RemoveCliArgument, cx| {
        let (provider, at) = (*provider, *at);
        update(cx, |settings| {
            let arguments = &mut settings.chat_cli_mut(provider).cli.arguments;
            if at < arguments.len() {
                arguments.remove(at);
            }
        });
    });
    cx.on_action(|ResetChatCli(provider): &ResetChatCli, cx| {
        let provider = *provider;
        update(cx, |settings| {
            settings.chat_clis.remove(provider.word());
            *provider_path_mut(settings, provider) = None;
        });
    });
    cx.on_action(|ClearCliArguments(provider): &ClearCliArguments, cx| {
        let provider = *provider;
        update(cx, |settings| settings.chat_cli_mut(provider).cli.arguments.clear());
    });
    cx.on_action(|SetChatHarness(provider, runs_in): &SetChatHarness, cx| {
        let (provider, runs_in) = (*provider, *runs_in);
        update(cx, |settings| settings.chat_cli_mut(provider).runs_in = runs_in);
    });
    cx.on_action(|SetCliEffort(provider, effort): &SetCliEffort, cx| {
        let (provider, effort) = (*provider, *effort);
        update(cx, |settings| settings.chat_cli_mut(provider).cli.effort = effort);
    });
    cx.on_action(|SetCliMode(provider, mode): &SetCliMode, cx| {
        let (provider, mode) = (*provider, *mode);
        update(cx, |settings| settings.chat_cli_mut(provider).cli.mode = mode);
    });
}

impl Settings {
    /// What the person set for `provider`'s chats, as it comes when they set nothing.
    pub fn chat_cli(&self, provider: harnesses::Harness) -> ChatCli {
        self.chat_clis.get(provider.word()).cloned().unwrap_or_default()
    }

    /// What the person sets for `provider`'s chats.
    pub fn chat_cli_mut(&mut self, provider: harnesses::Harness) -> &mut ChatCli {
        self.chat_clis.entry(provider.word().to_owned()).or_default()
    }
}

pub fn cli_effort_label(effort: Option<Effort>) -> &'static str {
    effort.map_or("The CLI's own", effort_label)
}

/// A menu of how hard `provider`'s CLI works, with `current` checked.
pub fn cli_effort_menu(provider: harnesses::Harness, current: Option<Effort>) -> NativeMenu {
    let choices = std::iter::once(None).chain(Effort::ALL.map(Some));
    checked_menu(choices, current, cli_effort_label, move |effort| {
        Box::new(SetCliEffort(provider, effort))
    })
}

pub fn cli_mode_label(mode: Option<Mode>) -> &'static str {
    mode.map_or("Same as all chats", mode_label)
}

/// A menu of what `provider`'s CLI may do without asking, with `current` checked.
pub fn cli_mode_menu(provider: harnesses::Harness, current: Option<Mode>) -> NativeMenu {
    let choices = std::iter::once(None).chain(Mode::ALL.map(Some));
    checked_menu(choices, current, cli_mode_label, move |mode| {
        Box::new(SetCliMode(provider, mode))
    })
}

/// The words of `text` as a shell reads a command line's: split at blanks, but for what's
/// quoted, and a backslash keeps the character after it. An error says what's wrong with it.
fn words(text: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (None | Some('"'), '\\') => {
                let kept = chars.next().ok_or("Nothing follows the last backslash.")?;
                word.get_or_insert_default().push(kept);
            }
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err("Close the quote.");
    }
    words.extend(word);
    Ok(words)
}

/// `words` as one line `words` reads back as them.
pub fn line(words: &[String]) -> String {
    let quoted = |word: &String| {
        let plain = !word.is_empty()
            && word.chars().all(|c| !c.is_whitespace() && !matches!(c, '\'' | '"' | '\\'));
        if plain {
            word.clone()
        } else {
            format!("'{}'", word.replace('\'', "'\\''"))
        }
    };
    words.iter().map(quoted).collect::<Vec<_>>().join(" ")
}

/// The variables `text` names, each as `NAME=value`, split as `words` splits.
fn variables(text: &str) -> Result<BTreeMap<String, String>, &'static str> {
    let named = |word: String| {
        let (name, value) = word.split_once('=').ok_or("Write each as NAME=value.")?;
        let starts = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        let rest = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if starts && rest {
            Ok((name.to_owned(), value.to_owned()))
        } else {
            Err("A name is letters, digits and underscores, and doesn't start with a digit.")
        }
    };
    words(text)?.into_iter().map(named).collect()
}

/// `variables` as one line `variables` reads back as them.
fn variables_line(variables: &BTreeMap<String, String>) -> String {
    let pairs: Vec<String> = (variables.iter())
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    line(&pairs)
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::{
        ClearCliArguments, CliText, Harness, add_cli_arguments, line, variables, variables_line,
        words, write_cli_text,
    };
    use koyo_daemon::harnesses;
    use crate::settings;
    use crate::test_support::init_settings;

    #[gpui_kit::test]
    fn what_is_written_for_a_cli_is_kept_as_its_words_or_refused(cx: &mut TestAppContext) {
        cx.update(init_settings);
        let claude = harnesses::Harness::Claude;
        let kept = |cx: &mut TestAppContext| cx.update(|cx| settings::get(cx).chat_cli(claude));
        cx.update(|cx| {
            let prompt = r#"--append-system-prompt "Answer in Portuguese.""#;
            assert_eq!(add_cli_arguments(claude, prompt, cx), Ok(()));
            let variables = "A=1 B='two words'";
            assert_eq!(write_cli_text(claude, CliText::Environment, variables, cx), Ok(()));
            assert_eq!(write_cli_text(claude, CliText::Model, "opus", cx), Ok(()));
            let refused = add_cli_arguments(claude, "--name 'open", cx);
            assert_eq!(refused, Err("Close the quote.".into()));
        });
        let chat = kept(cx);
        assert_eq!(chat.cli.arguments, ["--append-system-prompt", "Answer in Portuguese."]);
        assert_eq!(chat.cli.environment["B"], "two words");
        assert_eq!(chat.cli.model.as_deref(), Some("opus"));
        assert_eq!(chat.runs_in, Harness::Koyo, "writing its arguments doesn't move its chats");
        assert_eq!(chat.written(CliText::Environment), "A=1 'B=two words'");

        cx.update(|cx| cx.dispatch_action(&ClearCliArguments(claude)));
        assert!(kept(cx).cli.arguments.is_empty());
    }

    #[gpui_kit::test]
    fn a_provider_without_a_chat_view_runs_its_chats_in_its_own_cli(cx: &mut TestAppContext) {
        cx.update(init_settings);
        let opencode = harnesses::Harness::Opencode;
        let run_in = |cx: &mut TestAppContext| cx.read(|cx| settings::get(cx).new_chats_run_in());
        cx.update(|cx| {
            settings::update(cx, |settings| {
                opencode.word().clone_into(&mut settings.default_chat_provider);
            });
        });
        assert_eq!(run_in(cx), Harness::Cli, "as it comes");
        cx.update(|cx| {
            settings::update(cx, |settings| settings.chat_cli_mut(opencode).runs_in = Harness::Koyo);
        });
        assert_eq!(run_in(cx), Harness::Cli, "whatever was chosen");
    }

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn a_line_splits_at_blanks_but_for_what_is_quoted_or_kept_by_a_backslash() {
        let read = words(r#"--append-system-prompt "Answer in 'Portuguese'." --add-dir /my\ docs ''"#);
        let expected = ["--append-system-prompt", "Answer in 'Portuguese'.", "--add-dir", "/my docs", ""];
        assert_eq!(read, Ok(strings(&expected)));
        assert_eq!(words("  "), Ok(vec![]));
        assert_eq!(words("--name 'open"), Err("Close the quote."));
        assert_eq!(words("trailing\\"), Err("Nothing follows the last backslash."));
    }

    #[test]
    fn words_written_as_a_line_read_back_the_same() {
        let kept = strings(&["--model", "opus 5", "it's", "", r"a\b", r#"say "hi""#]);
        assert_eq!(words(&line(&kept)), Ok(kept));
    }

    #[test]
    fn variables_are_names_and_values_and_read_back_the_same() {
        let read = variables("ANTHROPIC_BASE_URL=https://gateway.example.com NOTE='a b'").unwrap();
        assert_eq!(read["ANTHROPIC_BASE_URL"], "https://gateway.example.com");
        assert_eq!(read["NOTE"], "a b");
        assert_eq!(variables(&variables_line(&read)), Ok(read));
        assert!(variables("no-equals").is_err());
        assert!(variables("1ST=x").is_err());
        assert!(variables("A-B=x").is_err());
    }
}
