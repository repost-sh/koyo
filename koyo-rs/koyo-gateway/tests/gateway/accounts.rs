//! The servers' Claude tokens across gateways: a token the person pairs a server with for an
//! account on one device reaches that server's gateway, which keeps what a process started there
//! is given, in the file its daemons read: the account in use where the server holds its token,
//! with that token, never another server's, gone as the records are removed or the gateway
//! stops; and its copies' folders in a file of their own, which the gateway's stop and
//! start leave as it is. A device that follows no one gives no token: its own login serves. Each
//! device has a home of its own, with its own Claude login.

use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use koyo_accounts::pool::{AccountKey, HostToken, Write, token_name};
use koyo_gateway_control::as_host::AsHost;
use koyo_gateway_control::kinds::CLAUDE_TOKEN;
use koyo_gateway_control::start::StartEnvironment;
use koyo_gateway_control::{Bytes, DeviceId, Key, Writing};

use super::{Host, wait_until};

const ANA_TOKEN: &str = "sk-ant-oat01-ana-stand-in";
const BOB_TOKEN: &str = "sk-ant-oat01-bob-stand-in";
const ALPHAS_TOKEN: &str = "sk-ant-oat01-alpha-stand-in";

fn key(email: &str) -> AccountKey {
    AccountKey {
        email: email.to_owned(),
        organization_uuid: "org-acme".to_owned(),
    }
}

/// What a process started with `token` for `email`'s account is given.
fn running_as(token: &str, email: &str) -> StartEnvironment {
    StartEnvironment::new(Some(token), Some(key(email).name()))
}

impl Host {
    /// Pairs `server` with `email`'s account by `token` from this device, as its window would, or
    /// unpairs it with `None`.
    fn pair(&self, server: DeviceId, email: &str, token: Option<&str>) {
        let key = Key {
            kind: CLAUDE_TOKEN,
            name: token_name(&server.to_string(), &key(email)).parse().unwrap(),
        };
        let given = token.map(|token| HostToken::new(token, 1_800_000_000.).unwrap().encode());
        self.record(key, given);
    }

    /// Makes `email`'s account the one in use from this device, as its window would.
    fn choose(&self, email: &str) {
        let write = Write::in_use(&key(email));
        self.record(write.key, write.value);
    }

    fn record(&self, key: Key, value: Option<Vec<u8>>) {
        let bytes = value.map(|value| Bytes::try_from(value).unwrap());
        let writing = bytes.as_ref().map_or(Writing::Removed, Writing::Bytes);
        self.client().write(key, writing).unwrap();
    }

    /// Signs its home's Claude Code in as `email`, in the profile its login environment names.
    fn sign_in(&self, email: &str) {
        let profile = self.home().join(".claude");
        std::fs::create_dir_all(&profile).unwrap();
        let config = serde_json::json!({"oauthAccount": {
            "emailAddress": email, "organizationUuid": "org-acme",
        }});
        std::fs::write(profile.join(".claude.json"), config.to_string()).unwrap();
    }

    /// What a terminal or a Claude Code its daemons start now is given of Claude, none with no
    /// file.
    fn started(&self) -> Option<StartEnvironment> {
        self.dir
            .start_environment()
            .exists()
            .then(|| StartEnvironment::read(&self.dir).unwrap())
    }

    /// The token a terminal or a Claude Code its daemons start now is given.
    fn token(&self) -> Option<String> {
        let environment = self.started()?;
        let mut vars = environment.vars();
        let token = vars.find(|(name, _)| *name == "CLAUDE_CODE_OAUTH_TOKEN");
        token.map(|(_, token)| token.to_owned())
    }
}

/// The file at `path` as it was written: its inode, which a write through a new file and a
/// rename replaces, and when.
fn written(path: &Path) -> (u64, i64, i64) {
    let meta = std::fs::metadata(path).unwrap();
    (meta.ino(), meta.mtime(), meta.mtime_nsec())
}

#[test]
fn a_device_that_follows_no_one_gives_no_token_whatever_the_pool_says() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    beta.sign_in("bob@example.com");
    alpha.pair(beta.device(), "ana@example.com", Some(ANA_TOKEN));
    alpha.pair(alpha.device(), "ana@example.com", Some(ALPHAS_TOKEN));
    alpha.choose("ana@example.com");
    wait_until("beta keeps what a process is given", || {
        beta.dir.start_environment().exists()
    });
    wait_until("alpha keeps what a process is given", || {
        alpha.dir.start_environment().exists()
    });
    assert_eq!(beta.token(), None, "beta's own login serves");
    assert_eq!(alpha.token(), None, "alpha's own login serves");
    let mode = std::fs::metadata(beta.dir.start_environment()).unwrap();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o777,
        0o600
    );
    beta.stop();
    assert!(
        !beta.dir.start_environment().exists(),
        "a gateway that stopped gives nothing"
    );
}

#[test]
fn a_server_runs_as_the_account_in_use_it_holds_and_keeps_its_copies_across_a_stop() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.follow(&alpha);
    alpha.linked(&beta);
    beta.sign_in("carl@example.com");
    alpha.pair(alpha.device(), "bob@example.com", Some(ALPHAS_TOKEN));
    alpha.pair(beta.device(), "ana@example.com", Some(ANA_TOKEN));
    alpha.pair(beta.device(), "bob@example.com", Some(BOB_TOKEN));

    wait_until("beta runs as the first account it holds, none in use", || {
        beta.started() == Some(running_as(ANA_TOKEN, "ana@example.com"))
    });
    let environment = beta.started().unwrap();
    let names: Vec<&str> = environment.vars().map(|(name, _)| name).collect();
    assert_eq!(names, ["CLAUDE_CODE_OAUTH_TOKEN"], "Claude's file holds the token alone");
    let host = AsHost::read(&beta.dir).unwrap().unwrap();
    assert_eq!(host.main, alpha.device());
    let copy = beta.data().join("harnesses/.claude").display().to_string();
    assert_eq!(host.given.vars.get("CLAUDE_CONFIG_DIR"), Some(&copy));
    let kept = written(&beta.dir.as_host());

    alpha.choose("bob@example.com");
    wait_until("beta follows the account in use with its own token", || {
        beta.started() == Some(running_as(BOB_TOKEN, "bob@example.com"))
    });

    let port = beta.address().port();
    beta.stop();
    assert!(!beta.dir.start_environment().exists(), "a stopped gateway gives no token");
    assert_eq!(written(&beta.dir.as_host()), kept, "a stopped gateway let its copies go");
    beta.launch(port);
    wait_until("beta, started again, runs as the account in use", || {
        beta.started() == Some(running_as(BOB_TOKEN, "bob@example.com"))
    });
    assert_eq!(written(&beta.dir.as_host()), kept, "a gateway started again wrote them anew");

    alpha.pair(beta.device(), "bob@example.com", None);
    wait_until("bob's unpaired: beta runs as ana", || {
        beta.started() == Some(running_as(ANA_TOKEN, "ana@example.com"))
    });
    alpha.pair(beta.device(), "ana@example.com", None);
    wait_until("beta holds none: it gives none", || beta.token().is_none());
}
