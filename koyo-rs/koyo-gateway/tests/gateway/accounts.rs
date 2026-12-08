//! The pool's Claude accounts across gateways (`docs/hosts.md` 5.2, H15): an account and its
//! token written on one device reach the other, and each gateway keeps what a process started
//! there is given, in the file its daemons read: the account in use's token where the machine's
//! own login is another account, nothing where it's that one, decided again as the login
//! changes, gone as the gateway stops; on a host, the token always, and its copies' folders in a
//! file of their own, which the gateway's stop and start leave as it is. Each device has a home
//! of its own, with its own Claude login.

use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use koyo_accounts::pool::{AccountKey, HostToken, PoolAccount};
use koyo_gateway_control::as_host::AsHost;
use koyo_gateway_control::kinds::{ACCOUNT, ACCOUNT_IN_USE, ACCOUNT_IN_USE_NAME};
use koyo_gateway_control::start::StartEnvironment;
use koyo_gateway_control::{Bytes, Key, KeyName, Kind, Writing};

use super::{Host, wait_until};

const ANA_TOKEN: &str = "sk-ant-oat01-ana-stand-in";

fn account(email: &str) -> AccountKey {
    AccountKey {
        email: email.to_owned(),
        organization_uuid: "org-acme".to_owned(),
    }
}

impl Host {
    /// Writes a record of the pool's accounts on this device, as its window would.
    fn record(&self, kind: Kind, name: KeyName, value: Vec<u8>) {
        let bytes = Bytes::try_from(value).unwrap();
        self.client()
            .write(Key { kind, name }, Writing::Bytes(&bytes))
            .unwrap();
    }

    /// Records `email`'s account, with `token` for hosts if given.
    fn record_account(&self, email: &str, token: Option<&str>) {
        let recorded = PoolAccount {
            key: account(email),
            account_uuid: format!("uuid-{email}"),
            organization_name: "Acme".to_owned(),
            token: token.map(|token| HostToken::new(token, 1_800_000_000.).unwrap()),
        };
        let name = recorded.key.name().parse().unwrap();
        self.record(ACCOUNT, name, recorded.encode());
    }

    /// Switches the pool's account in use to `email`'s, as a window does.
    fn switch_to(&self, email: &str) {
        self.record(ACCOUNT_IN_USE, ACCOUNT_IN_USE_NAME, account(email).encode());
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

    /// The token a terminal or a Claude Code its daemons start now is given.
    fn started(&self) -> Option<String> {
        let environment = StartEnvironment::read(&self.dir).unwrap();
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
fn the_account_in_use_and_its_token_reach_the_other_devices_daemons() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    alpha.sign_in("ana@example.com");
    beta.sign_in("bob@example.com");
    wait_until("beta keeps what a process is given", || {
        beta.dir.start_environment().exists()
    });
    assert_eq!(beta.started(), None, "no account in use yet: nothing");

    alpha.record_account("ana@example.com", Some(ANA_TOKEN));
    alpha.switch_to("ana@example.com");
    wait_until("beta gives ana's token", || {
        beta.started().as_deref() == Some(ANA_TOKEN)
    });
    let mode = std::fs::metadata(beta.dir.start_environment()).unwrap();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o777,
        0o600
    );
    assert_eq!(alpha.started(), None, "alpha's own login is ana: it serves");
    alpha.sign_in("cy@example.com");
    wait_until("alpha, signed in as another, gives ana's token", || {
        alpha.started().as_deref() == Some(ANA_TOKEN)
    });

    beta.record_account("bob@example.com", None);
    beta.switch_to("bob@example.com");
    wait_until("bob has no token: alpha gives nothing", || {
        alpha.started().is_none()
    });
    wait_until("beta's own login is bob: it serves", || {
        beta.started().is_none()
    });

    alpha.switch_to("ana@example.com");
    wait_until("the later switch, alpha's, holds on beta", || {
        beta.started().as_deref() == Some(ANA_TOKEN)
    });

    beta.stop();
    assert!(
        !beta.dir.start_environment().exists(),
        "a gateway that stopped gives nothing"
    );
}

#[test]
fn a_host_gives_the_account_in_uses_token_whoever_its_login_is_and_keeps_its_copies_across_a_stop()
{
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.follow(&alpha);
    alpha.linked(&beta);
    beta.sign_in("ana@example.com");
    alpha.record_account("ana@example.com", Some(ANA_TOKEN));
    alpha.switch_to("ana@example.com");

    wait_until("beta, whose own login is ana, gives ana's token", || {
        beta.started().as_deref() == Some(ANA_TOKEN)
    });
    let environment = StartEnvironment::read(&beta.dir).unwrap();
    let names: Vec<&str> = environment.vars().map(|(name, _)| name).collect();
    assert_eq!(names, ["CLAUDE_CODE_OAUTH_TOKEN"], "the account's file holds the account alone");
    let host = AsHost::read(&beta.dir).unwrap().unwrap();
    assert_eq!(host.main, alpha.device());
    let copy = beta.data().join("harnesses/.claude").display().to_string();
    assert_eq!(host.given.vars.get("CLAUDE_CONFIG_DIR"), Some(&copy));
    let kept = written(&beta.dir.as_host());

    let port = beta.address().port();
    beta.stop();
    assert!(!beta.dir.start_environment().exists(), "a stopped gateway gives no token");
    assert_eq!(written(&beta.dir.as_host()), kept, "a stopped gateway let its copies go");
    beta.launch(port);
    wait_until("beta, started again, gives ana's token", || {
        beta.started().as_deref() == Some(ANA_TOKEN)
    });
    assert_eq!(written(&beta.dir.as_host()), kept, "a gateway started again wrote them anew");
}
