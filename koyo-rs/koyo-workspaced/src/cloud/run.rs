//! What the network check, the base's build and an environment's making share: a container of
//! Incus's Debian 13 image with Koyo's profile, a command or script run in it as root, and the
//! container removed. Every container in the project `koyo-environments` is made with
//! `boot.autostart` false, so the server's boot never starts one, as Incus would start one that
//! leaves it unset and was running.

use std::io::Read;

use koyo_incus::{Client, Command, Config, Devices, IncusError, NewInstance, Source, StateChange};

use super::objects::PROFILE;

/// Incus's Debian 13 image (`images:debian/13`).
const DEBIAN: Source<'static> = Source::Image {
    server: "https://images.linuxcontainers.org",
    protocol: "simplestreams",
    alias: "debian/13",
};
/// The most of what a script wrote to its standard error a failure says.
const TAIL: usize = 2000;

/// How a script ended: its exit status, and the end of what it wrote to its standard error.
pub struct Ran {
    pub status: i32,
    pub said: String,
}

/// Makes the container `name` of Incus's Debian 13 image, with Koyo's profile, and starts it.
pub fn start(client: &Client, name: &str) -> Result<(), IncusError> {
    let new = NewInstance {
        name,
        source: DEBIAN,
        profiles: &[PROFILE],
        config: &environment_config(),
        devices: &Devices::new(),
    };
    client.create_instance(&new)?;
    client.change_state(name, StateChange::Start)
}

/// The configuration every container in the project `koyo-environments` is made with: the
/// server's boot never starts it.
pub fn environment_config() -> Config {
    Config::from([("boot.autostart".to_owned(), "false".to_owned())])
}

/// Runs `script` as root in the running container `name`, through `sh`, its input empty, and
/// says how it ended.
pub fn script(client: &Client, name: &str, script: &str) -> Result<Ran, IncusError> {
    as_root(client, name, &["sh", "-c", script], "/root")
}

/// Runs `argv` as root in the running container `name`, in the folder `cwd`, its input empty,
/// and says how it ended.
pub fn as_root(client: &Client, name: &str, argv: &[&str], cwd: &str) -> Result<Ran, IncusError> {
    let command = Command {
        argv: argv.iter().map(|word| (*word).to_owned()).collect(),
        environment: Config::new(),
        user: 0,
        group: 0,
        cwd: cwd.to_owned(),
    };
    let piped = client.exec(name, &command)?;
    drop(piped.stdin);
    let (mut stdout, mut stderr) = (piped.stdout, piped.stderr);
    let said = std::thread::scope(|scope| {
        let errors = scope.spawn(move || {
            let mut said = Vec::new();
            let _ = stderr.read_to_end(&mut said);
            said
        });
        let _ = std::io::copy(&mut stdout, &mut std::io::sink());
        (errors.join()).unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    });
    let status = piped.process.wait()?;
    let start = said.len().saturating_sub(TAIL);
    let said = String::from_utf8_lossy(&said[start..]).trim().to_owned();
    Ok(Ran { status, said })
}

/// Removes the container `name`, stopping it first, unless there's none.
pub fn remove(client: &Client, name: &str) -> Result<(), IncusError> {
    let (instance, _) = match client.instance(name) {
        Ok(found) => found,
        Err(error) if error.is_not_found() => return Ok(()),
        Err(error) => return Err(error),
    };
    if instance.status != "Stopped" {
        client.change_state(name, StateChange::ForceStop)?;
    }
    client.delete_instance(name)
}
