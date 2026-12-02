//! A chat that runs in a provider's own CLI, drawn by one of Koyo's terminals (`docs/chat.md`):
//! who it is, the one request that opens its terminal, what `koyo cli-chat` is asked, and the
//! environment the chat's CLI starts in. Nothing here knows the app, a CLI's flags, or what a
//! CLI reports: `koyo cli-chat run` asks the agent host what to start (`crate::chat`'s `cli`),
//! each time the terminal starts its process.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::Path;

use koyo_agent::protocol::ids::CliChatId;
pub use koyo_term_control::CliChat;
use koyo_term_control::{IfExists, OpenRequest, Selector};

/// The subcommand a chat's terminal runs (`run`), and its CLI runs to report (`report`).
pub const CLI_CHAT: &str = "cli-chat";

const RUN: &str = "run";
const REPORT: &str = "report";
const DATA_DIR: &str = "--data-dir";

/// What the terminal's environment holds that describes the shell that set it, and says
/// nothing true of the CLI started in its place.
const OF_THE_SHELL: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

/// A new chat in `provider`'s CLI.
pub fn mint(provider: &str) -> CliChat {
    CliChat {
        provider: provider.to_owned(),
        id: CliChatId::fresh().0,
    }
}

/// What opens `chat`'s terminal in the checkout at `worktree`, the first time and every time
/// after: this `koyo`, asked to run the chat on the host in `data_dir`. The command says nothing
/// of how the CLI starts, so the one a terminal keeps is right for as long as the chat lasts,
/// and the terminal starts its process again when it's opened after its process ended.
pub fn request(koyo: &Path, data_dir: &Path, chat: &CliChat, worktree: &Path) -> OpenRequest {
    OpenRequest {
        worktree: Some(Selector::Path(worktree.to_path_buf())),
        name: terminal_name(chat),
        command: vec![
            koyo.to_string_lossy().into_owned(),
            CLI_CHAT.to_owned(),
            RUN.to_owned(),
            chat.provider.clone(),
            chat.id.clone(),
            DATA_DIR.to_owned(),
            data_dir.to_string_lossy().into_owned(),
        ],
        cwd: None,
        env: BTreeMap::new(),
        size: None,
        labels: BTreeSet::new(),
        if_exists: IfExists::Attach,
        respawn: true,
        chat: Some(chat.clone()),
    }
}

/// What `chat`'s terminal is called in its worktree: the 32 digits of its id, which is a name
/// the daemon takes and no other chat's, so a chat never attaches to another's terminal.
pub fn terminal_name(chat: &CliChat) -> String {
    chat.id.chars().filter(|c| *c != '-').collect()
}

/// The title of a chat whose CLI leads the title it gives its terminal with a mark of what
/// it's doing (`CliStatus::marks_title`), as Claude Code leads its with `✳` and, at work, with
/// a spinner: the terminal's title without the mark. Koyo marks a chat's tab itself, from what
/// the CLI reports.
pub fn unmarked(of_terminal: &str) -> &str {
    let mut rest = of_terminal.chars();
    let marked = rest.next().is_some_and(|mark| !mark.is_alphanumeric());
    let named = rest.as_str().strip_prefix(' ').map(str::trim_start);
    named.filter(|name| marked && !name.is_empty()).unwrap_or(of_terminal)
}

/// What `koyo cli-chat` is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Start `chat`'s CLI in place of this process, as the host in `data_dir` says.
    Run { chat: CliChat, data_dir: String },
    /// Tell the host in `data_dir` what `provider`'s CLI said by `event`, given on the input.
    Report {
        provider: String,
        event: String,
        data_dir: String,
    },
}

/// Reads the words after `cli-chat`; an error is the usage.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Asked, String> {
    let words: Vec<String> = args.into_iter().collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        [RUN, provider, id, DATA_DIR, dir] if !provider.is_empty() && CliChatId::parse(id).is_some() => Ok(Asked::Run {
            chat: CliChat {
                provider: (*provider).to_owned(),
                id: (*id).to_owned(),
            },
            data_dir: (*dir).to_owned(),
        }),
        [REPORT, provider, event, DATA_DIR, dir] if !provider.is_empty() && !event.is_empty() => {
            Ok(Asked::Report {
                provider: (*provider).to_owned(),
                event: (*event).to_owned(),
                data_dir: (*dir).to_owned(),
            })
        }
        _ => Err(format!(
            "usage: koyo {CLI_CHAT} {RUN} <provider> <chat id> {DATA_DIR} <folder>\n       \
             koyo {CLI_CHAT} {REPORT} <provider> <event> {DATA_DIR} <folder>"
        )),
    }
}

/// The environment `chat`'s CLI starts in: what the host said (`launch`, the login shell's
/// with the person's own over it), then the terminal's own over that (`terminal`: its `TERM`,
/// the terminal and worktree Koyo's tools go by), then the chat's id. The `PATH` stays the
/// host's wherever it has one: the terminal daemon's is whatever started Koyo's, which finds
/// little. What the terminal's shell said of itself goes.
pub fn environment(
    launch: BTreeMap<String, String>,
    terminal: impl IntoIterator<Item = (OsString, OsString)>,
    chat: &CliChat,
) -> BTreeMap<OsString, OsString> {
    let mut environment: BTreeMap<OsString, OsString> = launch
        .into_iter()
        .map(|(name, value)| (name.into(), value.into()))
        .collect();
    for (name, value) in terminal {
        if name == "PATH" {
            environment.entry(name).or_insert(value);
        } else {
            environment.insert(name, value);
        }
    }
    for name in OF_THE_SHELL {
        environment.remove(std::ffi::OsStr::new(name));
    }
    environment.insert(CliChat::ENV.into(), chat.id.clone().into());
    environment
}

#[cfg(test)]
mod tests {
    use koyo_term_control::terminal::is_terminal_name;

    use super::*;

    const ID: &str = "0193a2f0-6c1e-7b3a-9f21-4d5e6f708192";

    #[test]
    fn a_marked_title_is_its_terminals_without_the_mark_its_cli_leads_it_with() {
        assert_eq!(unmarked("✳ Claude Code"), "Claude Code");
        assert_eq!(unmarked("◐ Fix the build"), "Fix the build");
        assert_eq!(unmarked("Fix the build"), "Fix the build");
        assert_eq!(unmarked("~/work — agy"), "~/work — agy");
        assert_eq!(unmarked("✳ "), "✳ ");
    }

    fn chat(provider: &str) -> CliChat {
        CliChat {
            provider: provider.to_owned(),
            id: ID.to_owned(),
        }
    }

    fn vars(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect()
    }

    fn strings(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_request_a_terminal_keeps_reads_back_as_the_chat_it_runs() {
        let chat = mint("claude");
        let koyo = Path::new("/Applications/Koyo.app/Contents/MacOS/koyo");
        let data = Path::new("/Users/ana/Library/Application Support/Koyo");
        let request = request(koyo, data, &chat, Path::new("/work"));
        assert_eq!(request.command[0], koyo.to_string_lossy());
        assert_eq!(request.command[1], CLI_CHAT);
        assert_eq!(request.chat.as_ref(), Some(&chat));
        assert_eq!(
            parse(request.command[2..].to_vec()),
            Ok(Asked::Run {
                chat,
                data_dir: data.to_string_lossy().into_owned(),
            })
        );
    }

    #[test]
    fn a_chats_terminal_has_a_name_the_daemon_takes_and_no_other_chats() {
        let (a, b) = (mint("claude"), mint("claude"));
        for chat in [&a, &b] {
            let name = terminal_name(chat);
            assert!(is_terminal_name(&name), "{name}");
            assert_eq!(name.len(), 32);
        }
        assert_ne!(terminal_name(&a), terminal_name(&b));
    }

    #[test]
    fn a_run_names_the_chat_and_the_host() {
        let words = ["run", "claude", ID, "--data-dir", "/data"];
        assert_eq!(
            parse(words.map(str::to_owned)),
            Ok(Asked::Run {
                chat: chat("claude"),
                data_dir: "/data".into(),
            })
        );
    }

    #[test]
    fn a_report_names_the_provider_the_event_and_the_host() {
        let words = ["report", "antigravity", "title", "--data-dir", "/data"];
        assert_eq!(
            parse(words.map(str::to_owned)),
            Ok(Asked::Report {
                provider: "antigravity".into(),
                event: "title".into(),
                data_dir: "/data".into(),
            })
        );
    }

    #[test]
    fn anything_else_is_answered_with_the_usage() {
        for words in [
            vec![],
            vec!["run", "claude", ID],
            vec!["run", "claude", ID, "--data-dir"],
            vec!["run", "claude", "not-an-id", "--data-dir", "/data"],
            vec!["run", "claude", &ID.to_uppercase(), "--data-dir", "/data"],
            vec!["run", "", ID, "--data-dir", "/data"],
            vec!["report", "claude", "", "--data-dir", "/data"],
            vec!["resume", "claude", ID, "--data-dir", "/data"],
        ] {
            let usage = parse(words.iter().map(|word| (*word).to_owned())).unwrap_err();
            assert!(usage.starts_with("usage: koyo cli-chat run"), "{words:?}");
        }
    }

    #[test]
    fn the_cli_starts_in_the_hosts_environment_under_the_terminals_own() {
        let chat = chat("claude");
        let launch = strings(&[
            ("PATH", "/Users/ana/.local/bin:/usr/bin"),
            ("HOME", "/Users/ana"),
            ("TERM", "dumb"),
            ("ANTHROPIC_BASE_URL", "https://gateway.example.com"),
            ("PWD", "/Users/ana"),
            ("SHLVL", "1"),
        ]);
        let terminal = vars(&[
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm-ghostty"),
            ("KOYO_TERMINAL", "term_01J0000000000000000000000A"),
            ("PWD", "/work"),
            ("OLDPWD", "/"),
            ("_", "/Applications/Koyo.app/Contents/MacOS/koyo"),
        ]);
        let expected: BTreeMap<OsString, OsString> = vars(&[
            ("PATH", "/Users/ana/.local/bin:/usr/bin"),
            ("HOME", "/Users/ana"),
            ("TERM", "xterm-ghostty"),
            ("ANTHROPIC_BASE_URL", "https://gateway.example.com"),
            ("KOYO_TERMINAL", "term_01J0000000000000000000000A"),
            (CliChat::ENV, ID),
        ])
        .into_iter()
        .collect();
        assert_eq!(environment(launch, terminal, &chat), expected);
    }

    #[test]
    fn a_host_that_names_no_path_leaves_the_terminals() {
        let chat = chat("fake");
        let environment = environment(BTreeMap::new(), vars(&[("PATH", "/usr/bin:/bin")]), &chat);
        assert_eq!(
            environment.get(std::ffi::OsStr::new("PATH")),
            Some(&OsString::from("/usr/bin:/bin"))
        );
    }
}
