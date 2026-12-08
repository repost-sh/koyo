//! What the network check and the base's build share: a container of Incus's Debian 13 image
//! with Koyo's profile, a script run in it as root, and the container removed.

use std::io::Read;

use koyo_incus::{Client, Command, Config, IncusError, NewInstance, Source, StateChange};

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
        config: &Config::new(),
    };
    client.create_instance(&new)?;
    client.change_state(name, StateChange::Start)
}

/// Runs `script` as root in the running container `name`, through `sh`, its input empty, and
/// says how it ended.
pub fn script(client: &Client, name: &str, script: &str) -> Result<Ran, IncusError> {
    let command = Command {
        argv: vec!["sh".to_owned(), "-c".to_owned(), script.to_owned()],
        environment: Config::new(),
        user: 0,
        group: 0,
        cwd: "/root".to_owned(),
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
