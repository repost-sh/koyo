//! `koyo cli-chat` (`docs/chat.md`): what a CLI chat's terminal runs, and what the chat's CLI
//! runs to say what it does. `run` asks the agent host what starts the chat, which only the
//! host knows, and becomes that program: the terminal's process is the CLI itself, started
//! again the same way every time. `report` passes on what the CLI gave it, as it came, and
//! prints what the host answers for the CLI to read.

use std::io::{self, Read as _, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Duration;

use koyo_agent::client::{self, Client, ClientError};
use koyo_agent::protocol::cli::{Launch, LaunchParams, ReportParams};
use koyo_agent::protocol::ids::CliChatId;
use koyo_agent::protocol::methods::{ClientKind, CliLaunch, CliReport};
use koyo_agent::protocol::wire::{HOST_VERSION, MAX_LINE_BYTES};
use serde_json::Value;

use super::host::host_program;
use crate::blocking::Blocking;
use crate::cli_chat::{self, Asked, CHAT_ENV, CliChat};

/// The most of what a CLI gives the reporter that's read, which leaves room for it in a
/// request's line: past it, the host hears of the event alone.
const MAX_PAYLOAD_BYTES: usize = MAX_LINE_BYTES / 2;

/// How long the reporter waits for the host: the CLI waits on its hook meanwhile.
const REPORT_TIMEOUT: Duration = Duration::from_secs(2);

/// Entrypoint for `koyo cli-chat`, given the words after it.
pub fn main(args: impl Iterator<Item = String>, may: Blocking<'_>) -> ExitCode {
    match cli_chat::parse(args) {
        Ok(Asked::Run { chat, data_dir }) => fail(&run(&chat, Path::new(&data_dir), may)),
        Ok(Asked::Report {
            provider,
            event,
            data_dir,
        }) => {
            report(provider, event, Path::new(&data_dir), may);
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

/// Becomes `chat`'s CLI, as the host in `data_dir` says to start it; it returns only to say
/// why it couldn't.
fn run(chat: &CliChat, data_dir: &Path, may: Blocking<'_>) -> String {
    match launch(chat, data_dir, may) {
        Ok(Launch::Ready { program, args, env }) => {
            let environment = cli_chat::environment(env, std::env::vars_os(), chat);
            let error = Command::new(&program)
                .args(args)
                .env_clear()
                .envs(environment)
                .exec();
            format!("Koyo couldn't start {program}: {error}.")
        }
        Ok(Launch::Refused { message }) | Err(message) => message,
    }
}

/// What the host says starts `chat` here, in the folder the terminal started this in.
fn launch(chat: &CliChat, data_dir: &Path, may: Blocking<'_>) -> Result<Launch, String> {
    let koyo = std::env::current_exe()
        .map_err(|error| format!("Koyo can't tell where its own program is: {error}."))?;
    let cwd = std::env::current_dir()
        .map_err(|error| format!("Koyo can't tell which folder this chat is in: {error}."))?;
    let host = host(data_dir, may)?;
    let params = LaunchParams {
        provider: chat.provider.clone(),
        chat: CliChatId(chat.id.clone()),
        cwd: cwd.to_string_lossy().into_owned(),
        koyo: koyo.to_string_lossy().into_owned(),
        data_dir: data_dir.to_string_lossy().into_owned(),
    };
    host.request::<CliLaunch>(&params)
        .map_err(|error| unanswered(&error))
}

/// A connection to the host in `data_dir`, started if it isn't running, as the app starts it.
/// A host of another build is left alone: only the app replaces one, once nothing runs in it.
fn host(data_dir: &Path, _: Blocking<'_>) -> Result<Client, String> {
    let program = host_program().ok_or("Koyo's agent host isn't where Koyo keeps it.")?;
    let dir = client::host_dir(data_dir);
    let command = || client::host_command(&program, &dir);
    let connected = Client::connect_or_start(&dir, command, ClientKind::Cli)
        .map_err(|error| unanswered(&error))?;
    if connected.hello.version == HOST_VERSION {
        Ok(connected.client)
    } else {
        Err(
            "Koyo's agent host is another version of Koyo's. Open Koyo, which starts its own, \
             then open the chat again."
                .to_owned(),
        )
    }
}

fn unanswered(error: &ClientError) -> String {
    match error {
        ClientError::Host(refusal) => refusal.message.clone(),
        other => format!("Koyo's agent host didn't answer: {other}."),
    }
}

/// Tells the host what the CLI said by `event`, and prints what the host answers. It tells a
/// host that runs, of this build, and waits a moment at most: a CLI that isn't a chat's, no
/// host, another build's or a slow one hears nothing, as a hook that fails would show in the
/// CLI, which has nothing to do with it.
fn report(provider: String, event: String, data_dir: &Path, may: Blocking<'_>) {
    let Some(chat) = std::env::var_os(CHAT_ENV).and_then(|chat| chat.into_string().ok()) else {
        return;
    };
    let payload = given(may);
    let dir = client::host_dir(data_dir);
    let Ok(Some(host)) = client::connect_if_running(&dir, ClientKind::Cli) else {
        return;
    };
    if host.hello.version != HOST_VERSION {
        return;
    }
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
    let read = io::stdin().take(most.saturating_add(1)).read_to_end(&mut text);
    if read.is_ok() && text.len() <= MAX_PAYLOAD_BYTES {
        serde_json::from_slice(&text).unwrap_or(Value::Null)
    } else {
        Value::Null
    }
}
