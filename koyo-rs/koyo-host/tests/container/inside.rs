//! This binary run as the command, on the stand-in at the socket it's told: `koyo container`
//! given its words, told where the stand-in's containers are as the command's starters tell it,
//! as `koyo container exec` runs; or, given
//! `cli-chat <folder> <program> [<arg>...]`, a CLI chat's start in that folder of the CLI the
//! host says is that program, as `koyo cli-chat run` starts it once the host has said. Either
//! holds its signals first, as the command does.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use koyo_agent::protocol::cli::Launch;
use koyo_host::blocking::Blocking;
use koyo_host::cli_chat;
use koyo_host::container::{self, signals};
use koyo_place::Site;
use koyo_term_control::CliChat;

/// The word that has this run start a CLI chat.
pub(super) const CHAT: &str = "cli-chat";
/// The chat's id.
pub(super) const ID: &str = "0193a2f0-6c1e-7b3a-9f21-4d5e6f708192";
/// What the host's launch puts in the CLI's environment.
pub(super) const FROM_HOST: (&str, &str) = ("FROM_HOST", "the host's");

pub(super) fn run(socket: &Path, words: Vec<String>) -> ExitCode {
    let held = signals::hold();
    let site = Site {
        incus: socket.to_owned(),
        layout: super::layout(socket),
    };
    match words.split_first() {
        Some((first, rest)) if first == CHAT => {
            let (cwd, cli) = rest.split_first().unwrap();
            let (program, args) = cli.split_first().unwrap();
            let launch = Launch::Ready {
                program: program.clone(),
                args: args.to_vec(),
                env: BTreeMap::from([(FROM_HOST.0.to_owned(), FROM_HOST.1.to_owned())]),
            };
            let chat = CliChat {
                provider: "claude".to_owned(),
                id: ID.to_owned(),
            };
            cli_chat::run::start(launch, &chat, cwd, &site.places(), held, Blocking::lent())
        }
        _ => {
            let mut words = words;
            let after_exec = words.len().min(1);
            words.splice(after_exec..after_exec, site.words());
            container::run(words, &held, Blocking::lent())
        }
    }
}
