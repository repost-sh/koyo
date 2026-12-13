//! What a held client's terminal is given to run with, and which process gets it.

use std::collections::BTreeMap;

use super::*;
use super::moved::wait_for;

/// The environment a held client opens a terminal with is its program's, in its container
/// alone: `koyo container exec`, which runs on the server, starts with none of it, so nothing
/// the client sets, a dynamic loader's variable among it, reaches a process on the server; it
/// takes it from a file of the daemon's, which it hands the program in the container.
#[test]
fn a_held_clients_environment_never_reaches_a_process_on_the_server() {
    let server = server("termd-held-environment");
    let held = held(&server, ClientKind::Relay);
    let asked = [("LD_PRELOAD", "/var/lib/koyo/work/web/held.so"), ("HELD_BY", "the agent")];
    let env: BTreeMap<String, String> = (asked.iter())
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    let request = OpenRequest {
        env,
        ..waiting("environment", of(Selector::Current))
    };
    held.open(&request).unwrap();
    let helper = server.seen.join("helper");
    wait_for(|| helper.exists());
    let started = fs::read_to_string(&helper).unwrap();
    for (name, value) in asked {
        let set = started.lines().any(|line| line.starts_with(&format!("{name}=")));
        assert!(!set, "the helper on the server started with {name}={value}: {started}");
    }
    let given = server.seen.join("given");
    wait_for(|| given.exists());
    let given = fs::read(given).unwrap();
    let given = String::from_utf8(given).unwrap();
    for (name, value) in asked {
        assert!(given.split('\0').any(|variable| variable == format!("{name}={value}")), "{given}");
    }
}
