//! What the daemon is told on its command line.

use std::collections::BTreeMap;
use std::ffi::CStr;
use std::path::PathBuf;
use std::time::Duration;

use koyo_gateway_control::{Build, GatewayDir, Name};
use koyo_rpc::serve::KEEPALIVE;

pub const USAGE: &str = "usage: koyo-gateway [--dir <folder>] [--name <name>] \
[--network tailscale|loopback|none] [--forward <package>=<socket>, once each] \
[--keepalive <milliseconds>] [--foreground]";

/// Where the gateway listens, which callers it hears and which hosts it calls (`net`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkKind {
    /// Tailscale's interface, the one a gateway listens on.
    Tailscale,
    /// 127.0.0.1, for tests: gateways on one machine, each on a port of its own.
    Loopback,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub dir: GatewayDir,
    /// The build this gateway came with: its release and the commit it was built from, which
    /// this device signs into its entry of the pool.
    pub build: Build,
    /// The name this device gives itself.
    pub name: Name,
    /// The network it's on: Tailscale unless told another; none as a client starts it while
    /// remote access is off, when it listens nowhere and calls no one.
    pub network: Option<NetworkKind>,
    /// The socket a member's calls of each package are passed on to, as `koyo.term.v1`: a daemon's
    /// forwarded socket. A package not here isn't offered.
    pub forwards: BTreeMap<String, PathBuf>,
    /// How long a connection of the front door may be idle before the gateway pings its peer,
    /// [`KEEPALIVE`] unless told another; a peer that doesn't answer within half of it is gone.
    pub keepalive: Duration,
    /// Logs to stderr rather than the log file.
    pub foreground: bool,
}

impl Config {
    /// The configuration `args` give to a gateway of the build of `release` and `commit`, the
    /// folder defaulting to the app's data folder plus `gateway`, the name to the machine's host
    /// name.
    pub fn from_args(
        release: &str,
        commit: &str,
        args: impl IntoIterator<Item = String>,
    ) -> Result<Config, String> {
        let mut args = args.into_iter();
        let mut dir = None;
        let mut name = None;
        let mut network = Some(NetworkKind::Tailscale);
        let mut forwards = BTreeMap::new();
        let mut keepalive = KEEPALIVE;
        let mut foreground = false;
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
            match arg.as_str() {
                "--dir" => dir = Some(GatewayDir::at(value()?)),
                "--name" => name = Some(value()?.parse::<Name>()?),
                "--network" => {
                    network = match value()?.as_str() {
                        "tailscale" => Some(NetworkKind::Tailscale),
                        "loopback" => Some(NetworkKind::Loopback),
                        "none" => None,
                        other => return Err(format!("no network {other}")),
                    };
                }
                "--forward" => {
                    let given = value()?;
                    let (package, socket) = given
                        .split_once('=')
                        .filter(|(package, socket)| is_package(package) && !socket.is_empty())
                        .ok_or_else(|| format!("--forward {given}: expected <package>=<socket>"))?;
                    forwards.insert(package.to_owned(), PathBuf::from(socket));
                }
                "--keepalive" => {
                    let millis: u64 = value()?
                        .parse()
                        .map_err(|error| format!("--keepalive: {error}"))?;
                    keepalive = Duration::from_millis(millis.max(2));
                }
                "--foreground" => foreground = true,
                other => return Err(format!("unknown argument {other}")),
            }
        }
        let dir = dir
            .or_else(GatewayDir::from_env)
            .ok_or("no data folder: set KOYO_DATA_DIR or pass --dir")?;
        let name = match name {
            Some(name) => name,
            None => host_name()?,
        };
        Ok(Config {
            dir,
            build: Build {
                release: release.parse()?,
                commit: commit.parse()?,
            },
            name,
            network,
            forwards,
            keepalive,
            foreground,
        })
    }
}

/// Whether `text` names a package of the schema's, as `koyo.term.v1`: words of lowercase letters
/// and digits, joined by dots.
fn is_package(text: &str) -> bool {
    text.contains('.')
        && text.split('.').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

/// The machine's host name.
fn host_name() -> Result<Name, String> {
    let mut buffer = [0u8; 256];
    // SAFETY: `gethostname` writes at most the length given into the buffer, which is that
    // long; the last byte is left for the terminating zero.
    let result = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len() - 1) };
    if result != 0 {
        return Err(format!(
            "no host name to name this device by: {}",
            std::io::Error::last_os_error()
        ));
    }
    let name = CStr::from_bytes_until_nul(&buffer)
        .map(|name| name.to_string_lossy().into_owned())
        .map_err(|error| format!("the host name doesn't read: {error}"))?;
    Name::try_from(name).map_err(|error| format!("the host name won't do: {error}; pass --name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    fn config(list: &[&str]) -> Result<Config, String> {
        Config::from_args("1.9", env!("KOYO_COMMIT"), args(list))
    }

    #[test]
    fn the_network_is_tailscale_unless_said_and_arguments_that_wont_do_are_refused() {
        let default = config(&["--dir", "/d", "--name", "n"]).unwrap();
        assert_eq!(default.network, Some(NetworkKind::Tailscale));
        assert_eq!(default.build.commit.as_str(), env!("KOYO_COMMIT"));
        let none = ["--dir", "/d", "--name", "n", "--network", "none"];
        assert_eq!(config(&none).unwrap().network, None);
        assert_eq!(
            config(&["--dir", "/d", "--port", "7000"]).unwrap_err(),
            "unknown argument --port"
        );
        assert!(config(&["--forward", "files=/x"]).is_err());
        assert!(config(&["--forward", "koyo.term.v1="]).is_err());
        let forwarded = ["--dir", "/d", "--name", "n", "--forward", "koyo.term.v1=/t.sock"];
        let forwards = config(&forwarded).unwrap().forwards;
        assert_eq!(forwards["koyo.term.v1"], PathBuf::from("/t.sock"));
        let long = "x".repeat(Name::MAX + 1);
        assert!(config(&["--dir", "/d", "--name", &long]).is_err());
        let unbuilt = Config::from_args("1.9", "HEAD", args(&["--dir", "/d", "--name", "n"]));
        assert!(unbuilt.is_err(), "a build with no commit was taken");
    }
}
