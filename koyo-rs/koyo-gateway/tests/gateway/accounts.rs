//! Claude's accounts across gateways: the account in use and its token, written to the pool on
//! one device, reach every gateway of the pool, Mac or server alike, which keeps what a process
//! started there is given in the file its daemons read: that account with its token, nothing
//! while none is in use; and on a server its copies' folders in a file of their own. The
//! gateway's stop and start leave both as they are. The accounts and the account in use outlive
//! the device that added them: the device that removes it takes them over.

use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use koyo_accounts::pool::{Email, SetupToken, Write};
use koyo_gateway_control::as_host::AsHost;
use koyo_gateway_control::kinds::{ACCOUNT, ACCOUNT_IN_USE};
use koyo_gateway_control::start::StartEnvironment;
use koyo_gateway_control::{Bytes, DeviceId, Key, Kind, Writing};

use super::{Host, wait_until};

const ANA_TOKEN: &str = "sk-ant-oat01-ana-stand-in";
const BOB_TOKEN: &str = "sk-ant-oat01-bob-stand-in";

fn email(typed: &str) -> Email {
    Email::new(typed).unwrap()
}

/// What a process started with `token` for `account` is given.
fn running_as(token: &str, account: &str) -> StartEnvironment {
    StartEnvironment::new(Some((account, token)))
}

impl Host {
    /// Adds `account` with `token` from this device, as its window would, or removes it with
    /// `None`.
    fn add(&self, account: &str, token: Option<&str>) {
        let token = token.map(|token| SetupToken::new(token, 1_800_000_000.).unwrap());
        self.record(Write::account(&email(account), token.as_ref()));
    }

    /// Makes `account` the one in use from this device, as its window would, or none with
    /// `None`.
    fn choose(&self, account: Option<&str>) {
        self.record(Write::in_use(account.map(email).as_ref()));
    }

    fn record(&self, write: Write) {
        let bytes = write.value.map(|value| Bytes::try_from(value).unwrap());
        let writing = bytes.as_ref().map_or(Writing::Removed, Writing::Bytes);
        self.client().write(write.key, writing).unwrap();
    }

    /// What a terminal or a Claude Code its daemons start now is given of Claude, none with no
    /// file.
    fn started(&self) -> Option<StartEnvironment> {
        self.dir
            .start_environment()
            .exists()
            .then(|| StartEnvironment::read(&self.dir).unwrap())
    }
}

/// The file at `path` as it was written: its inode, which a write through a new file and a
/// rename replaces, and when.
fn written(path: &Path) -> (u64, i64, i64) {
    let meta = std::fs::metadata(path).unwrap();
    (meta.ino(), meta.mtime(), meta.mtime_nsec())
}

#[test]
fn every_device_runs_as_the_account_in_use_with_its_token_and_as_none_without_one() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.follow(&alpha);
    alpha.linked(&beta);
    let none = StartEnvironment::default();
    wait_until("alpha gives nothing with no account", || alpha.started() == Some(none.clone()));
    wait_until("beta gives nothing with no account", || beta.started() == Some(none.clone()));
    let mode = std::fs::metadata(alpha.dir.start_environment()).unwrap();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o777,
        0o600
    );

    alpha.add("ana@example.com", Some(ANA_TOKEN));
    alpha.add("bob@example.com", Some(BOB_TOKEN));
    alpha.choose(Some("ana@example.com"));
    let ana = running_as(ANA_TOKEN, "ana@example.com");
    wait_until("the Mac runs as the account in use", || alpha.started() == Some(ana.clone()));
    wait_until("the server runs as the account in use", || beta.started() == Some(ana.clone()));
    let environment = beta.started().unwrap();
    let names: Vec<&str> = environment.vars().map(|(name, _)| name).collect();
    assert_eq!(names, ["CLAUDE_CODE_OAUTH_TOKEN"], "Claude's file holds the token alone");

    beta.choose(Some("bob@example.com"));
    let bob = running_as(BOB_TOKEN, "bob@example.com");
    wait_until("the Mac follows a switch made elsewhere", || alpha.started() == Some(bob.clone()));
    wait_until("the server follows the switch", || beta.started() == Some(bob.clone()));

    alpha.add("bob@example.com", Some(ANA_TOKEN));
    let replaced = running_as(ANA_TOKEN, "bob@example.com");
    wait_until("a replaced token serves at once", || beta.started() == Some(replaced.clone()));

    alpha.add("bob@example.com", None);
    wait_until("a removed account gives nothing", || alpha.started() == Some(none.clone()));
    wait_until("on the server too", || beta.started() == Some(none.clone()));

    alpha.choose(Some("ana@example.com"));
    wait_until("the Mac runs as ana again", || alpha.started() == Some(ana.clone()));
    alpha.choose(None);
    wait_until("none in use gives nothing", || alpha.started() == Some(none.clone()));
    wait_until("on the server too", || beta.started() == Some(none.clone()));
}

#[test]
fn a_server_keeps_its_copies_and_the_account_in_use_across_a_stop() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.follow(&alpha);
    alpha.linked(&beta);
    alpha.add("bob@example.com", Some(BOB_TOKEN));
    alpha.choose(Some("bob@example.com"));
    let bob = running_as(BOB_TOKEN, "bob@example.com");
    wait_until("beta runs as the account in use", || beta.started() == Some(bob.clone()));
    let host = AsHost::read(&beta.dir).unwrap().unwrap();
    assert_eq!(host.main, alpha.device());
    let copy = beta.data().join("harnesses/.claude").display().to_string();
    assert_eq!(host.given.vars.get("CLAUDE_CONFIG_DIR"), Some(&copy));
    let kept = written(&beta.dir.as_host());

    let port = beta.address().port();
    beta.stop();
    assert_eq!(beta.started(), Some(bob), "a stopped gateway let the account go");
    assert_eq!(written(&beta.dir.as_host()), kept, "a stopped gateway let its copies go");
    beta.launch(port);
    alpha.choose(None);
    wait_until("beta, started again, follows the pool", || {
        beta.started() == Some(StartEnvironment::default())
    });
    assert_eq!(written(&beta.dir.as_host()), kept, "a gateway started again wrote them anew");
}

#[test]
fn the_accounts_and_the_account_in_use_outlive_the_device_that_added_them() {
    let (mac, beta, gamma) = (Host::start("mac"), Host::start("beta"), Host::start("gamma"));
    beta.join(&mac);
    gamma.join(&mac);
    for (one, other) in [(&mac, &beta), (&mac, &gamma), (&beta, &gamma)] {
        one.linked(other);
    }
    mac.add("ana@example.com", Some(ANA_TOKEN));
    mac.choose(Some("ana@example.com"));
    let other: Kind = "file".parse().unwrap();
    let file = Key {
        kind: other.clone(),
        name: "notes".parse().unwrap(),
    };
    let notes = Bytes::try_from(b"x".to_vec()).unwrap();
    mac.client().write(file, Writing::Bytes(&notes)).unwrap();
    let ana = running_as(ANA_TOKEN, "ana@example.com");
    let by_mac = [mac.device()];
    for host in [&beta, &gamma] {
        wait_until("the Mac's account and file reach it", || {
            host.started() == Some(ana.clone()) && writers(host, &other) == by_mac
        });
    }

    beta.client().remove(mac.device()).unwrap();
    let heir = [beta.device()];
    for host in [&beta, &gamma] {
        wait_until("the Mac's file goes, its account and the one in use beta's", || {
            writers(host, &other).is_empty()
                && writers(host, &ACCOUNT) == heir
                && writers(host, &ACCOUNT_IN_USE) == heir
        });
        assert_eq!(host.started(), Some(ana.clone()), "{} lost the account in use", host.name);
    }
}

/// The devices that wrote the records of `kind` `host` holds, in its order.
fn writers(host: &Host, kind: &Kind) -> Vec<DeviceId> {
    let records = host.client().records(kind.clone()).unwrap();
    records.iter().map(koyo_gateway_control::Record::device).collect()
}
