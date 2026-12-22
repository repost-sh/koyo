//! A Mac's accounts on the phone, the Mac's app a stand-in (`mac`): followed with their usage, one
//! picked on the phone the one in use there, the Mac hearing the phone itself ask, and as the app
//! said them last while it's gone.

use koyo_app_api::accounts::{AccountPick, PickableAccount};
use koyo_app_api::ops::accounts::AccountProvider;
use koyo_phone::{Answer, PhoneError, Request, Service, ServiceState, Update};
use koyo_pool_api::DeviceId;
use koyo_rpc::Caller;
use koyo_workspace_control::WorktreeId;

use super::accounts::{ANA, BOB, listed};
use super::mac::MacApp;
use super::{TestPhone, WAIT, stands, started};

/// The accounts `update` says `host` has.
fn accounts(update: &Update, host: DeviceId) -> Option<Vec<PickableAccount>> {
    match update {
        Update::Accounts { host: of, accounts } if *of == host => Some(accounts.clone()),
        _ => None,
    }
}

/// The ids of the accounts in use among `accounts`.
fn in_use(accounts: &[PickableAccount]) -> Vec<&str> {
    let used = accounts.iter().filter(|each| each.account.in_use);
    used.map(|each| each.id.as_str()).collect()
}

#[test]
fn the_phone_follows_a_macs_accounts_and_picks_the_one_in_use() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let project = alpha.root().join("koyo");
    let mac = MacApp::start(&alpha.data(), &project, &WorktreeId("w".to_owned())).unwrap();
    assert_eq!(phone.phone().request(Request::Accounts { host }), Ok(Answer::Done));
    let first = phone.until("the accounts", |update| accounts(update, host));
    assert_eq!(in_use(&first), [ANA, "g1"]);
    let windows = |accounts: &[PickableAccount]| {
        let of = |each: &PickableAccount| each.account.windows.iter().map(|window| window.percent).collect();
        accounts.iter().map(of).collect::<Vec<Vec<_>>>()
    };
    assert_eq!(windows(&first), windows(&listed().accounts));

    let pick = |id: &str| Request::PickAccount {
        host,
        pick: AccountPick {
            provider: AccountProvider::Claude,
            id: id.to_owned(),
        },
    };
    assert_eq!(phone.phone().request(pick(BOB)), Ok(Answer::Done));
    let asked = mac.answered("account_pick", WAIT).unwrap();
    assert_eq!(asked.caller, Caller::Device(phone.phone().device().to_string()));
    phone.until("the account picked", |update| {
        (in_use(&accounts(update, host)?) == [BOB, "g1"]).then_some(())
    });
    assert!(matches!(phone.phone().request(pick("eve@example.com")), Err(PhoneError::App(_))));

    drop(mac);
    phone.until("the Mac's app gone", |update| {
        if let Some(said) = accounts(update, host) {
            assert_eq!(in_use(&said), [BOB, "g1"], "other accounts of a Mac gone");
        }
        let Update::State(state) = update else {
            return None;
        };
        (stands(state, host, Service::App) == Some(ServiceState::Offline)).then_some(())
    });
}
