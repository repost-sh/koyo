//! `koyo workspace splice <name>`, which the workspace service runs in a worktree's container
//! (`docs/cloud.md` 3.3, E7): it splices the JSON its standard input holds, none taking it out,
//! into the listed key `name` of the file a harness shares with other programs, `mcpServers` of
//! Claude Code's global config, as the harnesses find it in the environment it's given, under
//! the harness's own lock, every other key as it was (`koyo_gateway::copy::splice`), so it never
//! writes over what a Claude Code running there writes. Koyo's folder in the home, `.koyo`, is
//! its data folder.

use std::ffi::OsString;
use std::io::{self, Read as _};
use std::path::PathBuf;

/// Splices what standard input holds into the key `args` names.
pub fn main(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let (Some(name), None) = (args.next(), args.next()) else {
        return Err("usage: splice <name>".to_owned());
    };
    let mut value = Vec::new();
    (io::stdin().read_to_end(&mut value))
        .map_err(|error| format!("couldn't read {name}'s value: {error}"))?;
    let environment: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let home = (std::env::var_os("HOME").map(PathBuf::from))
        .filter(|home| home.is_absolute())
        .ok_or("HOME isn't a folder")?;
    let value = Some(value.as_slice()).filter(|value| !value.is_empty());
    koyo_gateway::copy::splice(&name, value, &environment, &home.join(".koyo"))
}
