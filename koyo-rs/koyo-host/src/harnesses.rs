//! `koyo harnesses <harness> --data <folder>`: where the harness is on this machine and its
//! version, as `koyo_daemon::harnesses` finds them for the data folder `folder`, with where it was
//! looked for, printed as JSON, `{"found":{"executable":"…","version":"…"},"sought":["…"]}`, or
//! `"found":null` where it's nowhere (`docs/hosts.md` 5.2). On a host, the device whose file
//! says it follows a main machine (`koyo_gateway_control::as_host`), that's Koyo's copy alone,
//! asked its version in the environment that file gives Koyo's copies, whether the gateway runs
//! or not; on any other device, the person's. The agent host runs it to start a harness, as the gateway calls the same rule to
//! install one, so the two never disagree on which program runs. The environment it's started in
//! is the login environment it looks in: the agent host starts it in the login shell's. The
//! version is asked of the harness now.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use koyo_agent::harness::Harness;
use koyo_daemon::harnesses::{self, Role, Versions};
use koyo_gateway_control::GatewayDir;
use koyo_gateway_control::as_host::AsHost;

use crate::blocking::Blocking;

/// The command's word.
pub const HARNESSES: &str = "harnesses";

/// What `koyo harnesses` is asked.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    harness: Harness,
    data: PathBuf,
}

/// Runs `koyo harnesses`, given the words after it.
pub fn main(args: impl Iterator<Item = String>, may: Blocking<'_>) -> ExitCode {
    match parse(args).and_then(|asked| found(&asked, may)) {
        Ok(json) => {
            let printed = writeln!(io::stdout(), "{json}");
            if printed.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(sentence) => {
            let _ = writeln!(io::stderr(), "{sentence}");
            ExitCode::FAILURE
        }
    }
}

/// What `asked` finds, and where it looked, as JSON.
fn found(asked: &Asked, _may: Blocking<'_>) -> Result<String, String> {
    let gateway = GatewayDir::in_data(&asked.data);
    let as_host = AsHost::read(&gateway).map_err(|error| {
        format!("Koyo couldn't read which machine this one follows: {error}")
    })?;
    let login: Vec<_> = std::env::vars_os().collect();
    let host = as_host.map(|host| host.given.over(&login));
    let role = match &host {
        Some(environment) => Role::Host { environment },
        None => Role::Main,
    };
    let lookup = harnesses::find(asked.harness, &asked.data, role, &login, &mut Versions::default());
    serde_json::to_string(&lookup).map_err(|error| error.to_string())
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Asked, String> {
    let usage = || {
        format!("usage: koyo {HARNESSES} <claude | antigravity | gemini | grok | opencode> --data <folder>")
    };
    let harness = args.next().ok_or_else(usage)?;
    let harness: Harness = (harness.parse())
        .map_err(|unknown: String| format!("{}\n{unknown}", usage()))?;
    match (args.next().as_deref(), args.next(), args.next()) {
        (Some("--data"), Some(data), None) if Path::new(&data).is_absolute() => Ok(Asked {
            harness,
            data: PathBuf::from(data),
        }),
        _ => Err(usage()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(words: &[&str]) -> Result<Asked, String> {
        parse(words.iter().map(|word| (*word).to_owned()))
    }

    #[test]
    fn a_harness_and_a_data_folder_are_asked_and_anything_else_is_answered_with_the_usage() {
        assert_eq!(
            parsed(&["gemini", "--data", "/d"]),
            Ok(Asked {
                harness: Harness::Gemini,
                data: "/d".into(),
            })
        );
        for words in [
            &[][..],
            &["codex", "--data", "/d"],
            &["claude"],
            &["claude", "--data"],
            &["claude", "--data", "d"],
            &["claude", "--data", "/d", "more"],
        ] {
            let usage = parsed(words).unwrap_err();
            assert!(usage.starts_with("usage: koyo harnesses"), "{words:?}");
        }
    }
}
