//! What `koyo cli-chat` does. `run` asks the agent host what starts the chat, which only the
//! host knows, and starts it: here, this process becomes that program, the terminal's process
//! the CLI itself, started again the same way every time; in a worktree's container, the CLI runs
//! there with a terminal of its own, as `koyo container exec --terminal` runs it, and this
//! process passes its terminal and signals through until it ends, and ends as it did. `report`
//! passes on what the CLI gave it, as it came, and prints what the host answers for the CLI to
//! read.

use std::io::{self, Read as _, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Duration;

use koyo_agent::client::{self, Client, ClientError, Connected};
use koyo_agent::protocol::cli::{Launch, LaunchParams, ReportParams};
use koyo_agent::protocol::ids::CliChatId;
use koyo_agent::protocol::methods::{CliLaunch, CliReport, ClientKind, HelloParams};
use koyo_agent::protocol::wire::MAX_LINE_BYTES;
use koyo_place::{Place, Places, Shell};
use koyo_term_control::CliChat;
use serde_json::Value;

use super::Asked;
use crate::blocking::Blocking;
use crate::container::signals::{self, Held};
use crate::container::{self, exec};
use crate::daemons::Daemon;

/// The most of what a CLI gives the reporter that's read, which leaves room for it in a
/// request's line: past it, the host hears of the event alone.
const MAX_PAYLOAD_BYTES: usize = MAX_LINE_BYTES / 2;

/// How long the reporter waits for the host: the CLI waits on its hook meanwhile.
const REPORT_TIMEOUT: Duration = Duration::from_secs(2);

/// Runs `koyo cli-chat` of Koyo's `release`, given the words after it. A run holds the signals
/// a CLI in a container is passed first, before anything starts a thread.
pub fn main(args: impl Iterator<Item = String>, release: &str, may: Blocking<'_>) -> ExitCode {
    let hello = HelloParams::new(ClientKind::Cli, release);
    match super::parse(args) {
        Ok(Asked::Run {
            chat,
            data_dir,
            cwd,
            site,
        }) => {
            let held = signals::hold();
            let at = (Path::new(&data_dir), &site.places());
            run(&chat, at, cwd, &hello, held, may)
        }
        Ok(Asked::Report {
            provider,
            event,
            data_dir,
        }) => {
            report(provider, event, Path::new(&data_dir), &hello, may);
            ExitCode::SUCCESS
        }
        Err(usage) => fail(&usage),
    }
}

/// Says why nothing started, on the terminal the chat shows.
fn fail(sentence: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "{sentence}");
    ExitCode::FAILURE
}

/// Starts `chat`'s CLI, of the folder `cwd`, this process's own when it's none, as the host in
/// `data_dir` says, here or in a container of `places`.
fn run(
    chat: &CliChat,
    (data_dir, places): (&Path, &Places),
    cwd: Option<String>,
    hello: &HelloParams,
    held: Held,
    may: Blocking<'_>,
) -> ExitCode {
    let cwd = match cwd.map_or_else(own_folder, Ok) {
        Ok(cwd) => cwd,
        Err(message) => return fail(&message),
    };
    match launch(chat, data_dir, &cwd, hello, may) {
        Ok(launch) => start(launch, chat, &cwd, places, held, may),
        Err(message) => fail(&message),
    }
}

/// Starts the CLI `launch` says starts `chat` in the folder `cwd`, with the signals `held`
/// held since before any thread started. Here, this process becomes it, and returns only to say
/// why it couldn't; in a container of `places`, it runs there with a terminal of its own, and
/// this process ends as it did.
pub fn start(
    launch: Launch,
    chat: &CliChat,
    cwd: &str,
    places: &Places,
    held: Held,
    may: Blocking<'_>,
) -> ExitCode {
    let (program, args, env) = match launch {
        Launch::Ready { program, args, env } => (program, args, env),
        Launch::Refused { message } => return fail(&message),
    };
    let environment = super::environment(env, std::env::vars_os(), chat);
    match places.of(Path::new(cwd)) {
        Place::Here => {
            held.release();
            let error = Command::new(&program)
                .args(args)
                .env_clear()
                .envs(environment)
                .exec();
            fail(&format!("Koyo couldn't start {program}: {error}."))
        }
        Place::Container(container) => {
            let asked = container::Asked {
                terminal: true,
                shell: Shell::Login,
                cwd: cwd.to_owned(),
                argv: [program].into_iter().chain(args).collect(),
            };
            match exec::config(environment) {
                Ok(environment) => exec::within(&container, &asked, &environment, &held, may),
                Err(name) => fail(&format!(
                    "Koyo can't start this chat in its container: its environment's {} isn't \
                     UTF-8, which the container can't be given.",
                    name.display()
                )),
            }
        }
    }
}

/// The folder this process started in, a chat's terminal kept from before it named its folder.
fn own_folder() -> Result<String, String> {
    std::env::current_dir()
        .map(|cwd| cwd.to_string_lossy().into_owned())
        .map_err(|error| format!("Koyo can't tell which folder this chat is in: {error}."))
}

/// What the host says starts `chat` in the folder `cwd`.
fn launch(
    chat: &CliChat,
    data_dir: &Path,
    cwd: &str,
    hello: &HelloParams,
    may: Blocking<'_>,
) -> Result<Launch, String> {
    let host = host(data_dir, hello, may)?;
    let params = LaunchParams {
        provider: chat.provider.clone(),
        chat: CliChatId(chat.id.clone()),
        cwd: cwd.to_owned(),
    };
    host.request::<CliLaunch>(&params)
        .map_err(|error| unanswered(&error))
}

/// A connection to the host in `data_dir`, started if it isn't running, as the app starts it
/// (`AgentHost`). A host of another protocol is left alone, and said to be behind or
/// ahead: only the app replaces a host, once nothing runs in it.
fn host(data_dir: &Path, hello: &HelloParams, may: Blocking<'_>) -> Result<Client, String> {
    let host = Daemon::agent_host(data_dir, may).map_err(|error| format!("{error}."))?;
    (host
        .connect_or_start(hello, may)
        .and_then(Connected::agreed))
    .map(|connected| connected.client)
    .map_err(|error| unanswered(&error))
}

fn unanswered(error: &ClientError) -> String {
    match error {
        ClientError::Host(refusal) => refusal.message.clone(),
        ClientError::Mismatch(_) => format!("Koyo can't start this chat: {error}."),
        other => format!("Koyo's agent host didn't answer: {other}."),
    }
}

/// Tells the host what the CLI said by `event`, and prints what the host answers. It tells a
/// host that runs, of this protocol, and waits a moment at most: a CLI that isn't a chat's, no
/// host, one of another protocol or a slow one hears nothing, as a hook that fails would show
/// in the CLI, which has nothing to do with it.
fn report(
    provider: String,
    event: String,
    data_dir: &Path,
    hello: &HelloParams,
    may: Blocking<'_>,
) {
    let Some(chat) = std::env::var_os(CliChat::ENV).and_then(|chat| chat.into_string().ok()) else {
        return;
    };
    let payload = given(may);
    let dir = koyo_daemon::agent_host::dir(data_dir);
    let Ok(Some(running)) = client::connect_if_running(&dir, hello) else {
        return;
    };
    let Ok(host) = running.agreed() else {
        return;
    };
    let params = ReportParams {
        provider,
        chat: CliChatId(chat),
        event,
        payload,
    };
    if let Ok(reported) = (host.client).request_within::<CliReport>(&params, REPORT_TIMEOUT) {
        let _ = io::stdout().write_all(reported.output.as_bytes());
    }
}

/// What the CLI gave on the input, as JSON; nothing when it isn't JSON or is too long to pass.
fn given(_: Blocking<'_>) -> Value {
    let most = u64::try_from(MAX_PAYLOAD_BYTES).unwrap_or(u64::MAX);
    let mut text = Vec::new();
    let read = io::stdin()
        .take(most.saturating_add(1))
        .read_to_end(&mut text);
    if read.is_ok() && text.len() <= MAX_PAYLOAD_BYTES {
        serde_json::from_slice(&text).unwrap_or(Value::Null)
    } else {
        Value::Null
    }
}
