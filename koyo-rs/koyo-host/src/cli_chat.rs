//! `koyo cli-chat` (`docs/chat.md`): what a CLI chat's terminal runs, on the host the terminal
//! is on, and what the chat's CLI runs to say what it does. The terminal daemon builds the
//! chat's command (`CliChat::command`), with the chat's folder; this reads it back, and gives
//! the CLI the environment it starts in. Nothing here knows a CLI's flags or what a CLI
//! reports: `run` asks the agent host what to start, each time the terminal starts its
//! process, and starts it here or in the worktree's container the folder is in.

pub mod run;

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};

use koyo_agent::ids::CliChatId;
use koyo_place::{HOME, INCUS, Site, WORK};
use koyo_term_control::CliChat;

/// The command a chat's terminal runs (`run`), and its CLI runs to report (`report`): the
/// words the host's daemon builds a chat's command with.
pub const CLI_CHAT: &str = CliChat::SUBCOMMAND;

const RUN: &str = CliChat::RUN;
const REPORT: &str = "report";
const DATA_DIR: &str = CliChat::DATA_DIR;
/// The word before a container's door, which a report from a CLI chat in a container names in
/// place of the data folder: the container reaches the host through its door alone.
const DOOR: &str = "--door";
/// The word before the chat's folder, which a terminal kept from before it was said leaves out:
/// that terminal's process starts in the chat's folder (design R11).
const CWD: &str = CliChat::CWD;

/// What the terminal's environment holds that describes the shell that set it, and says
/// nothing true of the CLI started in its place.
const OF_THE_SHELL: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

/// What `koyo cli-chat` is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Start `chat`'s CLI, of the folder `cwd`, this process's own when it names none, as the
    /// host in `data_dir` says, here or in a container of `site`.
    Run {
        chat: CliChat,
        data_dir: String,
        cwd: Option<String>,
        site: Site,
    },
    /// Tell the host `to` reaches what `provider`'s CLI said by `event`, given on the input.
    Report {
        provider: String,
        event: String,
        to: ReportTo,
    },
}

/// Where a report goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportTo {
    /// The host in this data folder, from a CLI chat here.
    DataDir(String),
    /// The host behind this door, from a CLI chat in a worktree's container.
    Door(String),
}

/// Reads the words after `cli-chat`; an error is the usage.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Asked, String> {
    let words: Vec<String> = args.into_iter().collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        [RUN, provider, id, DATA_DIR, dir, rest @ ..]
            if !provider.is_empty() && CliChatId::parse(id).is_some() =>
        {
            let (cwd, site) = run_words(rest)?;
            Ok(Asked::Run {
                chat: CliChat {
                    provider: (*provider).to_owned(),
                    id: (*id).to_owned(),
                },
                data_dir: (*dir).to_owned(),
                cwd,
                site,
            })
        }
        [REPORT, provider, event, kind @ (DATA_DIR | DOOR), at]
            if !provider.is_empty() && !event.is_empty() =>
        {
            let to = if *kind == DOOR {
                ReportTo::Door((*at).to_owned())
            } else {
                ReportTo::DataDir((*at).to_owned())
            };
            Ok(Asked::Report {
                provider: (*provider).to_owned(),
                event: (*event).to_owned(),
                to,
            })
        }
        _ => Err(usage()),
    }
}

/// The words of a run after its data folder: the chat's folder, which a terminal kept from
/// before it was said leaves out, and where its containers are, a server's for each left out.
fn run_words(words: &[&str]) -> Result<(Option<String>, Site), String> {
    let amiss = |missing: String| format!("{}\n{missing}", usage());
    let (mut cwd, mut site) = (None, Site::server());
    let mut words = words.iter().map(|word| (*word).to_owned());
    while let Some(word) = words.next() {
        match word.as_str() {
            CWD if cwd.is_none() => cwd = Some(words.next().ok_or_else(usage)?),
            other if site.take(other, &mut words).map_err(amiss)? => {}
            _ => return Err(usage()),
        }
    }
    Ok((cwd, site))
}

fn usage() -> String {
    format!(
        "usage: koyo {CLI_CHAT} {RUN} <provider> <chat id> {DATA_DIR} <folder> [{CWD} <folder>] \
         [{INCUS} <socket>] [{WORK} <folder>] [{HOME} <folder>]\n       \
         koyo {CLI_CHAT} {REPORT} <provider> <event> {DATA_DIR} <folder>|{DOOR} <socket>"
    )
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
        environment.remove(OsStr::new(name));
    }
    environment.insert(CliChat::ENV.into(), chat.id.clone().into());
    environment
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const ID: &str = "0193a2f0-6c1e-7b3a-9f21-4d5e6f708192";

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
    fn the_command_the_daemon_builds_reads_back_as_the_chat_it_runs_where_its_containers_are() {
        let chat = chat("claude");
        let koyo = Path::new("/Applications/Koyo.app/Contents/MacOS/koyo");
        let data = Path::new("/Users/ana/Library/Application Support/Koyo");
        let folder = Path::new("/srv/work/web");
        let site = Site {
            incus: "/srv/incus.sock".into(),
            layout: koyo_place::Layout {
                work: "/srv/work".to_owned(),
                home: "/srv/home".to_owned(),
            },
        };
        let mut command = chat.command(koyo, data, folder);
        command.extend(site.words());
        assert_eq!(command[0], koyo.to_string_lossy());
        assert_eq!(command[1], CLI_CHAT);
        assert_eq!(
            parse(command[2..].to_vec()),
            Ok(Asked::Run {
                chat,
                data_dir: data.to_string_lossy().into_owned(),
                cwd: Some(folder.to_string_lossy().into_owned()),
                site,
            })
        );
    }

    #[test]
    fn a_run_names_the_chat_the_host_and_the_chats_folder_unless_kept_from_before() {
        let words = ["run", "claude", ID, "--data-dir", "/data"];
        assert_eq!(
            parse(words.map(str::to_owned)),
            Ok(Asked::Run {
                chat: chat("claude"),
                data_dir: "/data".into(),
                cwd: None,
                site: Site::server(),
            })
        );
        let folder = "/var/lib/koyo/work/web";
        let words = ["run", "claude", ID, "--data-dir", "/data", "--cwd", folder];
        assert_eq!(
            parse(words.map(str::to_owned)),
            Ok(Asked::Run {
                chat: chat("claude"),
                data_dir: "/data".into(),
                cwd: Some(folder.into()),
                site: Site::server(),
            })
        );
    }

    #[test]
    fn a_report_names_the_provider_the_event_and_the_host_or_the_door_it_reaches() {
        let words = ["report", "antigravity", "title", "--data-dir", "/data"];
        assert_eq!(
            parse(words.map(str::to_owned)),
            Ok(Asked::Report {
                provider: "antigravity".into(),
                event: "title".into(),
                to: ReportTo::DataDir("/data".into()),
            })
        );
        let words = ["report", "claude", "Stop", "--door", "/data/gateway/door.sock"];
        assert_eq!(
            parse(words.map(str::to_owned)),
            Ok(Asked::Report {
                provider: "claude".into(),
                event: "Stop".into(),
                to: ReportTo::Door("/data/gateway/door.sock".into()),
            })
        );
    }

    #[test]
    fn anything_else_is_answered_with_the_usage() {
        for words in [
            vec![],
            vec!["run", "claude", ID],
            vec!["run", "claude", ID, "--data-dir"],
            vec!["run", "claude", ID, "--data-dir", "/data", "--cwd"],
            vec!["run", "claude", ID, "--data-dir", "/data", "--dir", "/w/web"],
            vec!["run", "claude", ID, "--data-dir", "/data", "--cwd", "/w/a", "/w/b"],
            vec!["run", "claude", "not-an-id", "--data-dir", "/data"],
            vec!["run", "claude", &ID.to_uppercase(), "--data-dir", "/data"],
            vec!["run", "", ID, "--data-dir", "/data"],
            vec!["report", "claude", "", "--data-dir", "/data"],
            vec!["report", "claude", "Stop", "--cwd", "/data"],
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
            environment.get(OsStr::new("PATH")),
            Some(&OsString::from("/usr/bin:/bin"))
        );
    }
}
