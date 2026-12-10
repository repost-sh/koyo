//! What the network check, the base's build and an environment's making share: a container of
//! Incus's Debian 13 image with Koyo's profile, a command or script run in it as root, and the
//! container removed. Every container in the project `koyo-environments` is made with
//! `boot.autostart` false, so the server's boot never starts one, as Incus would start one that
//! leaves it unset and was running. And how every container of Koyo's starts (`docs/cloud.md`
//! 3.3): up, its own systemd running and saying so, its network online and its system started,
//! before anything runs in it but the ask to say so again ([`up`], [`until_up`]).

use std::fmt;
use std::io::Read;
use std::time::{Duration, Instant};

use koyo_incus::{
    Client, Command, Config, Contents, Devices, Events, Folder, IncusError, NewInstance, Push,
    Source, StateChange,
};

use super::objects::PROFILE;

/// Incus's Debian 13 image (`images:debian/13`).
const DEBIAN: Source<'static> = Source::Image {
    server: "https://images.linuxcontainers.org",
    protocol: "simplestreams",
    alias: "debian/13",
};
/// The most of what a script wrote to its standard error a failure says.
const TAIL: usize = 2000;
/// What a container Koyo starts runs first, as root, once its system has said it runs: it ends
/// once the container is up.
pub const UP: &str = include_str!("up.sh");
/// The unit that has the container's systemd tell Incus its system runs, through Incus's guest
/// API (`/dev/incus/sock`), which makes the container "Ready".
pub const READY_UNIT: &str = include_str!("koyo-ready.service");
/// The drop-in that has `multi-user.target` want [`READY_UNIT`].
pub const READY_WANTED: &str = include_str!("koyo-ready.conf");
/// Where [`READY_UNIT`] goes in a container.
const UNIT: &str = "/etc/systemd/system/koyo-ready.service";
/// The folder of `multi-user.target`'s drop-ins, and where [`READY_WANTED`] goes in it.
const DROP_INS: &str = "/etc/systemd/system/multi-user.target.d";
const WANTED: &str = "/etc/systemd/system/multi-user.target.d/koyo.conf";
/// What asks a running container's systemd to run [`READY_UNIT`] again, so its system says it
/// runs again, which Incus forgets whenever its daemon restarts. It returns once the start is
/// queued, so the wait after it bounds it.
const ASK: [&str; 4] = ["systemctl", "start", "--no-block", "koyo-ready.service"];
/// How long a container's system may take to say it runs, from when Koyo waits for it.
const READY: Duration = Duration::from_secs(120);

/// How a script ended: its exit status, and the end of what it wrote to its standard error.
pub struct Ran {
    pub status: i32,
    pub said: String,
}

/// Why a container Koyo started isn't up.
#[derive(Debug)]
pub enum Down {
    /// Incus didn't start it, tell of it, or run what waits for it, as it says.
    Incus(IncusError),
    /// It stopped before its system said it runs.
    Stopped,
    /// Its system didn't say it runs within [`READY`].
    Silent,
    /// Its network didn't come online: no IPv4 address came from the host within 30 s.
    NoAddress,
    /// Its system didn't finish starting, as `up.sh` said.
    Unstarted(String),
}

impl fmt::Display for Down {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Down::Incus(error) => fmt::Display::fmt(error, f),
            Down::Stopped => f.write_str("The container stopped before its system said it was up."),
            Down::Silent => {
                f.write_str("The container's system didn't say it was up within 2 minutes.")
            }
            Down::NoAddress => f.write_str(
                "The container's network didn't come up: no address came from the server within 30 seconds.",
            ),
            Down::Unstarted(said) => write!(f, "The container's system didn't finish starting: {said}"),
        }
    }
}

/// Makes the container `name` of Incus's Debian 13 image, with Koyo's profile, gives it the unit
/// that says its system runs ([`ready_unit`]), and starts it: up, as [`up`] says.
pub fn start(client: &Client, name: &str) -> Result<(), Down> {
    let new = NewInstance {
        name,
        source: DEBIAN,
        profiles: &[PROFILE],
        config: &environment_config(),
        devices: &Devices::new(),
    };
    client.create_instance(&new).map_err(Down::Incus)?;
    ready_unit(client, name).map_err(Down::Incus)?;
    up(client, name)
}

/// Writes [`READY_UNIT`] and [`READY_WANTED`] into the stopped container `name`, root's, mode
/// 0644, so its systemd runs the unit as it starts: a container copied from one that has them,
/// the base's, has them too.
fn ready_unit(client: &Client, name: &str) -> Result<(), IncusError> {
    let file = |path| Push {
        path,
        uid: 0,
        gid: 0,
        mode: 0o644,
        create_dirs: false,
    };
    let unit = Contents::Bytes(READY_UNIT.as_bytes());
    client.push_file(name, &file(UNIT), unit)?;
    let folder = Folder {
        path: DROP_INS,
        uid: 0,
        gid: 0,
        mode: 0o755,
    };
    client.make_folder(name, &folder)?;
    client.push_file(name, &file(WANTED), Contents::Bytes(READY_WANTED.as_bytes()))
}

/// Starts the container `name`, and returns once it's up: once its own systemd, which its start
/// starts, has said its system runs ([`READY_UNIT`]), then as [`started`] says. Its project's
/// lifecycle events are followed before it's started, so none is missed.
pub fn up(client: &Client, name: &str) -> Result<(), Down> {
    let mut events = client.lifecycle_events().map_err(Down::Incus)?;
    client.change_state(name, StateChange::Start).map_err(Down::Incus)?;
    said_ready(&mut events, name)?;
    started(client, name)
}

/// Returns once the running container `name` is up, whoever started it, Koyo or the server's
/// boot, and however long ago: once its system has said it runs, then as [`started`] says. Incus
/// says a container whose system said so is "Ready" until its daemon restarts, which forgets it;
/// one that runs but isn't is asked to say it again ([`ASK`]), whatever the ask's exit status,
/// as a system still starting can't take it and says so as it comes up, then waited for. Its
/// project's lifecycle events are followed before it's read, so none is missed between. One
/// that reads as stopped fails at once.
pub fn until_up(client: &Client, name: &str) -> Result<(), Down> {
    let mut events = client.lifecycle_events().map_err(Down::Incus)?;
    let (instance, _) = client.instance(name).map_err(Down::Incus)?;
    match instance.status.as_str() {
        "Ready" => {}
        "Stopped" => return Err(Down::Stopped),
        _ => {
            as_root(client, name, &ASK, "/").map_err(Down::Incus)?;
            said_ready(&mut events, name)?;
        }
    }
    started(client, name)
}

/// Returns once the container `name`'s system says it runs: once Incus says `instance-ready` of
/// it among `events`, its project's lifecycle events, followed since before what has it say so.
/// Those of other objects, or of none named, go by. One that stops first fails at once, as does
/// the follow's end, an event Incus sends not as its API says among what ends it; one whose
/// system says nothing within [`READY`] fails then.
fn said_ready(events: &mut Events, name: &str) -> Result<(), Down> {
    let deadline = Instant::now() + READY;
    while let Some(event) = events.next(deadline).map_err(Down::Incus)? {
        if event.name.as_deref() != Some(name) {
            continue;
        }
        match event.action.as_str() {
            "instance-ready" => return Ok(()),
            "instance-stopped" | "instance-shutdown" => return Err(Down::Stopped),
            _ => {}
        }
    }
    Err(Down::Silent)
}

/// Returns once `up.sh`, run as root in the container `name` once its system says it runs, has
/// seen its network online and its system started, `systemd-resolved` among what started. Incus
/// says a container runs once its init does, before systemd has set up `/run/systemd`, which
/// systemd's own waits need, and long before its network or its resolver, so what runs in it
/// before would race its boot.
fn started(client: &Client, name: &str) -> Result<(), Down> {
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
