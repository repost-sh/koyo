//! What the network check, the base's build and an environment's making share: a container of
//! Incus's Debian 13 image with Koyo's profile, a command or script run in it as root, and the
//! container removed. Every container in the project `koyo-environments` is made with
//! `boot.autostart` false, so the server's boot never starts one, as Incus would start one that
//! leaves it unset and was running. And how every container of Koyo's starts: up, its network
//! online and its system started, before anything runs in it ([`up`]).

use std::fmt;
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
/// What a container Koyo starts runs first, as root: it ends once the container is up.
pub const UP: &str = include_str!("up.sh");

/// How a script ended: its exit status, and the end of what it wrote to its standard error.
pub struct Ran {
    pub status: i32,
    pub said: String,
}

/// Why a container Koyo started isn't up.
#[derive(Debug)]
pub enum Down {
    /// Incus didn't start it, or run what waits for it, as it says.
    Incus(IncusError),
    /// Its network didn't come online: no IPv4 address came from the host within 30 s.
    NoAddress,
    /// Its system didn't finish starting, as `up.sh` said.
    Unstarted(String),
}

impl fmt::Display for Down {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Down::Incus(error) => fmt::Display::fmt(error, f),
            Down::NoAddress => f.write_str(
                "The container's network didn't come up: no address came from the server within 30 seconds.",
            ),
            Down::Unstarted(said) => write!(f, "The container's system didn't finish starting: {said}"),
        }
    }
}

/// Makes the container `name` of Incus's Debian 13 image, with Koyo's profile, and starts it:
/// up, as [`up`] says.
pub fn start(client: &Client, name: &str) -> Result<(), Down> {
    let new = NewInstance {
        name,
        source: DEBIAN,
        profiles: &[PROFILE],
        config: &environment_config(),
        devices: &Devices::new(),
    };
    client.create_instance(&new).map_err(Down::Incus)?;
    up(client, name)
}

/// Starts the container `name`, and returns once it's up ([`until_up`]).
pub fn up(client: &Client, name: &str) -> Result<(), Down> {
    client.change_state(name, StateChange::Start).map_err(Down::Incus)?;
    until_up(client, name)
}

/// Returns once the running container `name` is up (`up.sh`, as root), at once when it is: its
/// network online and its system started, `systemd-resolved` among what started. Incus says a
/// container runs once its init does, long before either, whoever started it, Koyo or the
/// server's boot, so what runs in it next would race its boot: a name looked up as its address
/// comes can find no resolver yet.
pub fn until_up(client: &Client, name: &str) -> Result<(), Down> {
    let ran = script(client, name, UP).map_err(Down::Incus)?;
    match ran.status {
        0 => Ok(()),
        3 => Err(Down::NoAddress),
        _ => Err(Down::Unstarted(ran.said)),
    }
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
