//! A Linux host updated by another member of its pool (`docs/remote.md` 7.6), end to end: two
//! gateways of this crate's program on loopback, the host's run from an install in a folder of its
//! own, as `<root>/versions/<release>-<commit>/koyo`; the caller asking through its gateway's hosts socket
//! as the app does; the host's gateway carrying the update out with `koyo update`'s own code, which
//! fetches the release over HTTPS from a server of the test's own (`openssl s_server`, trusted
//! through `CURL_CA_BUNDLE`), checks it and has its `koyo install`, a stand-in, put it in place. No
//! job is registered, so nothing restarts and the update ends saying so.
#![cfg(target_os = "linux")]

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use koyo_gateway_control::local::{self, Listening};
use koyo_gateway_control::update::{Artifact, Heard, Outcome, Request, Step};
use koyo_gateway_control::{Build, GatewayDir};

use super::{PROGRAM, WAIT, release, scratch};

/// The version the host is asked to update to: another than this crate's, which it runs.
const NEXT: &str = "0.2.0";
/// The commit [`NEXT`] was built from.
const NEXT_COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// The folder [`NEXT`] is installed in.
fn next_build() -> String {
    koyo_host::install::folder(NEXT, NEXT_COMMIT)
}

/// A server of HTTPS on loopback that serves the files of a folder, stopped when dropped.
struct Served {
    server: Child,
    port: u16,
    /// The certificate it presents, for curl to trust.
    certificate: PathBuf,
}

impl Served {
    fn folder(folder: &Path, keys: &Path) -> Served {
        std::fs::create_dir_all(keys).unwrap();
        let (certificate, key) = (keys.join("cert.pem"), keys.join("key.pem"));
        let made = Command::new("openssl")
            .args([
                "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
            ])
            .args([
                "-subj",
                "/CN=127.0.0.1",
                "-addext",
                "subjectAltName=IP:127.0.0.1",
            ])
            .arg("-keyout")
            .arg(&key)
            .arg("-out")
            .arg(&certificate)
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(made.success(), "openssl made no certificate");
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let server = Command::new("openssl")
            .args(["s_server", "-quiet", "-WWW", "-accept", &port.to_string()])
            .arg("-cert")
            .arg(&certificate)
            .arg("-key")
            .arg(&key)
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let until = Instant::now() + WAIT;
        while TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).is_err() {
            assert!(Instant::now() < until, "the HTTPS server never listened");
            std::thread::park_timeout(Duration::from_millis(50));
        }
        Served {
            server,
            port,
            certificate,
        }
    }

    fn address(&self) -> String {
        format!("https://127.0.0.1:{}", self.port)
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// The artifact of [`NEXT`] for this processor, in `folder`, holding stand-ins for the two
/// programs, its `koyo install` putting its version in place as the real one does: what it
/// weighs and hashes to, and its target.
fn publish(folder: &Path, made: &Path) -> Artifact {
    std::fs::create_dir_all(folder).unwrap();
    release::programs(made, &next_build());
    let arch = std::env::consts::ARCH;
    let target = format!("{arch}-unknown-linux-gnu");
    let artifact = folder.join(format!("koyo-{NEXT}-{target}.tar.gz"));
    let (sha256, bytes) = release::artifact(made, &artifact);
    Artifact {
        target,
        address: String::new(),
        sha256,
        bytes,
    }
}

/// A gateway of this crate's program run as `program`, on the data folder `data` and home
/// `home`, whose login shell's `PATH` holds none of the machine's harnesses
/// ([`super::login::login_home`]), called `name`, trusting `certificate` for HTTPS: its folder.
fn gateway(program: &Path, data: &Path, home: &Path, name: &str, certificate: &Path) -> GatewayDir {
    super::login::login_home(home).unwrap();
    let dir = GatewayDir::at(data.join("gateway"));
    std::fs::create_dir_all(dir.root()).unwrap();
    std::fs::write(dir.settings(), r#"{"port": 0}"#).unwrap();
    let mut command = Command::new(program);
    command
        .args(["gateway", "--network", "loopback"])
        .args(["--name", name])
        .env("KOYO_DATA_DIR", data)
        .env("HOME", home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("GEMINI_CLI_HOME", home)
        .env("SHELL", "/bin/sh")
        .env("CURL_CA_BUNDLE", certificate);
    koyo_daemon::start(&dir.daemon(), command).unwrap();
    dir
}

fn stop(dir: &GatewayDir) {
    let _ = koyo_gateway_control::own::stop(dir);
}

/// `steps` with the downloads between the first and the last left out: how many come depends on
/// how the bytes arrive.
fn told(said: Vec<Heard>) -> Vec<Heard> {
    said.into_iter()
        .filter(|said| match said {
            Heard::Step(Step::Downloading { received, of }) => *received == 0 || received == of,
            _ => true,
        })
        .collect()
}

#[test]
fn a_linux_host_asked_by_a_member_fetches_checks_and_installs_the_release() {
    let root = scratch("update-linux");
    let install = root.join("i");
    let running = koyo_host::install::folder(env!("CARGO_PKG_VERSION"), koyo_host::COMMIT);
    let runs = install.join("versions").join(&running);
    std::fs::create_dir_all(&runs).unwrap();
    std::fs::copy(PROGRAM, runs.join("koyo")).unwrap();
    std::os::unix::fs::symlink(
        Path::new("versions").join(&running),
        install.join("current"),
    )
    .unwrap();
    let release = root.join("r");
    let mut artifact = publish(&release, &root.join("made"));
    let served = Served::folder(&release, &root.join("k"));
    artifact.address = served.address();

    let homes = [root.join("hb"), root.join("ha")];
    for home in &homes {
        std::fs::create_dir_all(home).unwrap();
    }
    let host = gateway(
        &install.join("current").join("koyo"),
        &root.join("db"),
        &homes[0],
        "beta",
        &served.certificate,
    );
    let caller = gateway(
        Path::new(PROGRAM),
        &root.join("da"),
        &homes[1],
        "alpha",
        &served.certificate,
    );
    let code = koyo_gateway_control::connect(&host)
        .unwrap()
        .mint_code(Duration::from_secs(60))
        .unwrap();
    let joined = koyo_gateway_control::connect(&caller)
        .unwrap()
        .join_pool(code.join_code(), false);
    assert!(joined.is_ok(), "{joined:?}");
    let beta = koyo_gateway_control::connect(&host)
        .unwrap()
        .status()
        .unwrap();
    assert!(matches!(beta.listening, Listening::At(_)));

    let request = Request {
        build: Build {
            release: NEXT.parse().unwrap(),
            commit: NEXT_COMMIT.parse().unwrap(),
        },
        artifacts: vec![artifact.clone()],
        end_terminals: false,
    };
    let hosts = koyo_daemon::connect(&caller.hosts()).unwrap();
    let updating = local::update(hosts, beta.device, request).unwrap();
    let said: Vec<Heard> = updating.map(Result::unwrap).collect();
    stop(&caller);
    stop(&host);
    let of = artifact.bytes;
    assert_eq!(
        told(said),
        [
            Heard::Step(Step::Downloading { received: 0, of }),
            Heard::Step(Step::Downloading { received: of, of }),
            Heard::Step(Step::Checking),
            Heard::Step(Step::Unpacking),
            Heard::Step(Step::Installing),
            Heard::Step(Step::Installed),
            Heard::Ended(Outcome::Updated),
        ]
    );
    assert_eq!(
        std::fs::read_link(install.join("current")).unwrap(),
        Path::new("versions").join(next_build())
    );
    let _ = std::fs::remove_dir_all(&root);
}
