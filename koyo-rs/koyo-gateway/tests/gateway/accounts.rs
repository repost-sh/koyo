//! The pool's Claude accounts across gateways (`docs/hosts.md` 5.2, H15): an account and its
//! token written on one device reach the other, and each gateway keeps the account in use in the
//! file its daemons read, which says what a process started there gets: the account in use's
//! token where the machine's own login is another account, nothing where it's that one. Each
//! device has a home of its own, with its own Claude login.

use std::path::{Path, PathBuf};

use koyo_accounts::Vars;
use koyo_accounts::pool::{
    self, AccountKey, HostToken, IN_USE_FILE, InUseFile, PoolAccount, machine_login, read_in_use,
    token_for_start,
};
use koyo_gateway_control::{Bytes, Key, Writing};

use super::{Host, wait_until};

const ANA_TOKEN: &str = "sk-ant-oat01-ana-stand-in";

fn account(email: &str) -> AccountKey {
    AccountKey {
        email: email.to_owned(),
        organization_uuid: "org-acme".to_owned(),
    }
}

fn key(kind: &str, name: &str) -> Key {
    Key {
        kind: kind.parse().unwrap(),
        name: name.parse().unwrap(),
    }
}

impl Host {
    /// Writes a record of the pool's accounts on this device, as its window would.
    fn record(&self, kind: &str, name: &str, value: Vec<u8>) {
        let bytes = Bytes::try_from(value).unwrap();
        self.client()
            .write(key(kind, name), Writing::Bytes(&bytes))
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
        self.record(pool::ACCOUNT, &recorded.key.name(), recorded.encode());
    }

    /// Switches the pool's account in use to `email`'s, as a window does.
    fn switch_to(&self, email: &str) {
        self.record(pool::IN_USE, pool::IN_USE_NAME, account(email).encode());
    }

    fn in_use_file(&self) -> PathBuf {
        self.dir.root().join(IN_USE_FILE)
    }

    fn in_use(&self) -> Option<InUseFile> {
        read_in_use(&self.in_use_file())
    }

    /// A home of this device's own, its Claude login `email`'s.
    fn home_signed_in(&self, email: &str) -> PathBuf {
        let home = self.root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let config = serde_json::json!({"oauthAccount": {
            "emailAddress": email, "organizationUuid": "org-acme",
        }});
        std::fs::write(home.join(".claude.json"), config.to_string()).unwrap();
        home
    }
}

/// What a terminal or a Claude Code its daemons start now gets, in `home`.
fn started(host: &Host, home: &Path) -> Option<String> {
    let login = machine_login(home, &Vars::default());
    token_for_start(host.in_use().as_ref(), login.as_ref()).map(str::to_owned)
}

#[test]
fn the_account_in_use_and_its_token_reach_the_other_devices_daemons() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let alpha_home = alpha.home_signed_in("ana@example.com");
    let beta_home = beta.home_signed_in("bob@example.com");
    assert_eq!(beta.in_use(), None, "no account in use yet: no file");

    alpha.record_account("ana@example.com", Some(ANA_TOKEN));
    alpha.switch_to("ana@example.com");
    wait_until("beta keeps ana in use with her token", || {
        beta.in_use()
            .is_some_and(|file| file.key == account("ana@example.com") && file.token.is_some())
    });
    let mode = std::fs::metadata(beta.in_use_file()).unwrap();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o777,
        0o600
    );
    assert_eq!(started(&beta, &beta_home).as_deref(), Some(ANA_TOKEN));
    assert_eq!(
        started(&alpha, &alpha_home),
        None,
        "alpha's own login is ana: it serves"
    );

    beta.record_account("bob@example.com", None);
    beta.switch_to("bob@example.com");
    wait_until("alpha keeps bob in use", || {
        alpha
            .in_use()
            .is_some_and(|file| file.key == account("bob@example.com"))
    });
    assert_eq!(alpha.in_use().unwrap().token, None);
    assert_eq!(
        started(&alpha, &alpha_home),
        None,
        "bob has no token: nothing is set"
    );
    assert_eq!(
        started(&beta, &beta_home),
        None,
        "beta's own login is bob: it serves"
    );

    alpha.switch_to("ana@example.com");
    wait_until("the later switch, alpha's, holds on beta", || {
        beta.in_use()
            .is_some_and(|file| file.key == account("ana@example.com"))
    });
    assert_eq!(started(&beta, &beta_home).as_deref(), Some(ANA_TOKEN));

    beta.stop();
    assert_eq!(
        beta.in_use(),
        None,
        "a gateway that stopped leaves no account in use"
    );
}
