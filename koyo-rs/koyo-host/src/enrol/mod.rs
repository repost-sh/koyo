//! The script that enrols a host over SSH (`docs/remote.md` 8): one POSIX `sh` script, run on
//! the host by `ssh -t <destination> <command>` in a Koyo terminal, or pasted into a shell
//! there (Copy Command). It readies a Linux server for Koyo's cloud (`docs/cloud.md` 3.1): it
//! probes the server, stops where Koyo already runs as the user SSH signed in as, makes the user
//! Koyo runs as, `koyo`, installs git (`docs/hosts.md` H13) and Incus where the server has none,
//! lets Koyo's containers through the server's firewall where it's one it knows, and readies
//! `koyo`'s service manager; then, as `koyo`, it fetches Koyo and checks it, installs
//! it, keeps it running and joins this Mac's pool, saying in the terminal what it does and what
//! went wrong, calling the server by the name the person gave it. Each step tests its result
//! first, so running it again repairs. A Mac stops at once (`docs/cloud.md` C2); the Mac's own
//! steps stay in the script, frozen. The script is a fixed template, `enrol.sh`, after the facts
//! of this enrolment, each a `name='value'` line held to a closed alphabet, so no value can end
//! its quotes ([`script`]). It travels in base64 inside a fixed command that every login shell
//! reads alike ([`command`]), which is how it runs itself again as `koyo`.

use std::fmt::{self, Write as _};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use koyo_gateway_control::JoinCode;

/// The script after the facts.
const TEMPLATE: &str = include_str!("enrol.sh");

/// What the script is told: what the server is called, the release to install and how to check
/// it, and the code that joins this Mac's pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The name the person gave the server: the host part of the destination SSH reaches it at,
    /// which is what the script calls it in all it says.
    pub host: String,
    /// The release's version, as dotted numbers.
    pub version: String,
    /// The commit the release was built from, its full hash: with the version it names the
    /// folder the build is installed in ([`crate::install::folder`]).
    pub commit: String,
    /// The release's Linux artifacts; none for a Koyo that carries none, which adds no Linux
    /// host: the script stops on one, saying so.
    pub linux: Option<Linux>,
    /// The Mac release, which the frozen Mac steps fetch; none for a Koyo that isn't one.
    pub mac: Option<Mac>,
    /// This Mac's gateway and the code a host joins its pool with.
    pub join: JoinCode,
}

/// The Mac release, as a Mac host fetches it and holds it to this Mac's Koyo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mac {
    /// The `https://` address of the release's feed, the image of the release it offers beside
    /// it (`docs/updates.md` 2.1).
    pub feed: String,
    /// The designated requirement of this Mac's Koyo, which a Mac host's image and app must
    /// satisfy, as `codesign -d -r-` writes it.
    pub requirement: String,
}

/// The release's Linux artifacts, one for each processor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linux {
    /// The `https://` address of the folder they're in, each
    /// `koyo-<version>-<arch>-unknown-linux-gnu.tar.gz`.
    pub artifacts: String,
    pub aarch64: Artifact,
    pub x86_64: Artifact,
}

/// A Linux artifact of the release, for one processor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    /// Its SHA-256, in lowercase hex.
    pub sha256: String,
    pub bytes: u64,
    /// The oldest glibc its programs run on, as dotted numbers.
    pub glibc: String,
}

/// A fact the script can't carry: it holds what a value of its kind never does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unfit {
    /// The fact's name in the script.
    pub fact: &'static str,
    pub value: String,
}

impl fmt::Display for Unfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "The enrolment script can't carry the {} {:?}: it isn't one.",
            self.fact, self.value
        )
    }
}

impl std::error::Error for Unfit {}

/// The characters a fact may hold, by its kind.
#[derive(Clone, Copy)]
enum Alphabet {
    /// A host as a destination names it: a name, an alias of SSH's or an address.
    Host,
    /// Numbers with dots between: a version, a size.
    Dotted,
    /// An `https://` address.
    Https,
    /// A SHA-256 in lowercase hex.
    Sha256,
    /// A commit's full hash, in lowercase hex.
    Commit,
    /// A designated requirement: words, quoted strings, brackets, comparisons and comments.
    Requirement,
    /// An IP address and port, as a socket address writes it.
    Address,
    /// A code's secret, as it's written: digits and a space.
    Secret,
}

impl Alphabet {
    fn holds(self, value: &str) -> bool {
        let bytes = value.as_bytes();
        match self {
            Alphabet::Host => {
                !bytes.is_empty()
                    && (bytes.iter())
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-._:/[]%".contains(byte))
            }
            Alphabet::Dotted => dotted(value),
            Alphabet::Https => value.strip_prefix("https://").is_some_and(|rest| {
                !rest.is_empty()
                    && (rest.bytes()).all(|byte| {
                        byte.is_ascii_alphanumeric() || b"-._~:/%@+=&?,".contains(&byte)
                    })
            }),
            Alphabet::Sha256 => sha256(value),
            Alphabet::Commit => commit(value),
            Alphabet::Requirement => {
                !bytes.is_empty()
                    && (bytes.iter()).all(|byte| {
                        byte.is_ascii_alphanumeric() || b" \"._-=[]()/*<>!&|,:@+~".contains(byte)
                    })
            }
            Alphabet::Address => {
                !bytes.is_empty()
                    && (bytes.iter()).all(|byte| byte.is_ascii_hexdigit() || b".:[]".contains(byte))
            }
            Alphabet::Secret => {
                !bytes.is_empty()
                    && (bytes.iter()).all(|byte| byte.is_ascii_digit() || *byte == b' ')
            }
        }
    }
}

/// Whether `value` is numbers with dots between, as a version and a size are.
pub(crate) fn dotted(value: &str) -> bool {
    (value.split('.'))
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether `value` is a commit's full hash, 40 or 64 digits of lowercase hex.
pub(crate) fn commit(value: &str) -> bool {
    matches!(value.len(), 40 | 64)
        && (value.bytes()).all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Whether `value` is a SHA-256 in lowercase hex.
pub(crate) fn sha256(value: &str) -> bool {
    value.len() == 64
        && (value.bytes()).all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The script that enrols a host with `facts`: each fact a `name='value'` line, then the
/// template. An error names the fact that isn't what its kind holds.
pub fn script(facts: &Facts) -> Result<String, Unfit> {
    let mut lines = vec![
        ("host", facts.host.clone(), Alphabet::Host),
        ("version", facts.version.clone(), Alphabet::Dotted),
        ("commit", facts.commit.clone(), Alphabet::Commit),
    ];
    if let Some(linux) = &facts.linux {
        lines.push(("artifacts", linux.artifacts.clone(), Alphabet::Https));
        for (arch, artifact) in [
            (
                ["aarch64_sha256", "aarch64_bytes", "aarch64_glibc"],
                &linux.aarch64,
            ),
            (
                ["x86_64_sha256", "x86_64_bytes", "x86_64_glibc"],
                &linux.x86_64,
            ),
        ] {
            let [sha256, bytes, glibc] = arch;
            lines.push((sha256, artifact.sha256.clone(), Alphabet::Sha256));
            lines.push((bytes, artifact.bytes.to_string(), Alphabet::Dotted));
            lines.push((glibc, artifact.glibc.clone(), Alphabet::Dotted));
        }
    }
    if let Some(mac) = &facts.mac {
        lines.push(("feed", mac.feed.clone(), Alphabet::Https));
        lines.push(("requirement", mac.requirement.clone(), Alphabet::Requirement));
    }
    lines.extend([
        ("address", facts.join.address.to_string(), Alphabet::Address),
        ("code", facts.join.secret.to_string(), Alphabet::Secret),
    ]);
    let mut script = String::new();
    for (fact, value, alphabet) in lines {
        if !alphabet.holds(&value) {
            return Err(Unfit { fact, value });
        }
        let _ = writeln!(script, "{fact}='{value}'");
    }
    script.push_str(TEMPLATE);
    Ok(script)
}

/// The command a host's login shell runs `script` with, whichever shell it is: `sh` given the
/// script in base64 as its `$0`, to decode and run, where the script finds itself to run again
/// as another user. Its fixed part has no backslash, `!` or inner single quote, which fish, tcsh
/// and the POSIX shells would each read otherwise, and base64 is inert in all of them. What
/// `ssh -t <destination>` is given, and what Copy Command copies.
pub fn command(script: &str) -> String {
    format!(
        "sh -c 'eval \"$(printf %s \"$0\" | base64 -d)\"' {}",
        STANDARD.encode(script)
    )
}

#[cfg(test)]
mod tests;
