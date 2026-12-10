//! The pool's Claude accounts whatever remote access is: off, the gateway its clients start, on
//! no network, keeps them and gives the account in use with its token; `on` puts that gateway on
//! the network and `off` takes it off, the accounts kept either way. A device removed from the
//! pool starts over, a device of its own with none of them.

use koyo_accounts::pool::{Email, SetupToken, Write};
use koyo_gateway_control::kinds::ACCOUNT;
use koyo_gateway_control::start::StartEnvironment;
use koyo_gateway_control::{Bytes, Client, Listening, Writing};

use super::{Host, WAIT};

const ANA: &str = "ana@example.com";
const ANA_TOKEN: &str = "sk-ant-oat01-ana-stand-in";

#[test]
fn off_the_gateway_its_clients_start_keeps_the_accounts_and_switching_keeps_them_too() {
    let alpha = Host::new("alpha");
    let own = alpha.own_gateway();
    let mut client = own.connect().unwrap();
    assert_eq!(client.status().unwrap().listening, Listening::Off);
    add_ana(&mut client);
    let ana = StartEnvironment::new(Some((ANA, ANA_TOKEN)));
    until_given(&alpha, &ana);

    assert_eq!(alpha.said(&["on"]), format!("On at {}.\n", alpha.address()));
    assert_eq!(accounts(&mut alpha.gateway()), [ANA]);
    until_given(&alpha, &ana);

    alpha.said(&["off"]);
    let mut client = own.connect().unwrap();
    assert_eq!(client.status().unwrap().listening, Listening::Off);
    assert_eq!(accounts(&mut client), [ANA]);
    until_given(&alpha, &ana);
}

#[test]
fn a_device_removed_starts_over_with_a_key_of_its_own_and_none_of_the_pools_accounts() {
    let (alpha, beta) = (Host::new("alpha"), Host::new("beta"));
    alpha.said(&["on"]);
    beta.join(&alpha);
    add_ana(&mut alpha.gateway());
    until_given(&beta, &StartEnvironment::new(Some((ANA, ANA_TOKEN))));
    let removed = beta.device();

    beta.said(&["remove", "beta"]);
    let mut client = beta.own_gateway().connect().unwrap();
    let status = client.status().unwrap();
    assert_eq!(status.listening, Listening::Off);
    assert_ne!(status.device, removed);
    assert_eq!(accounts(&mut client), Vec::<String>::new());
    until_given(&beta, &StartEnvironment::default());
    let given = beta.daemons.gateway_dir().start_environment();
    assert!(!given.exists(), "what the device was given went with the pool it left");
}

/// Adds ana's account through `client` and makes it the one in use, as the window does.
fn add_ana(client: &mut Client) {
    let ana = Email::new(ANA).unwrap();
    let token = SetupToken::new(ANA_TOKEN, 1_800_000_000.).unwrap();
    for write in [Write::account(&ana, Some(&token)), Write::in_use(Some(&ana))] {
        let bytes = Bytes::try_from(write.value.unwrap()).unwrap();
        client.write(write.key, Writing::Bytes(&bytes)).unwrap();
    }
}

/// The accounts the gateway `client` reaches holds, by email.
fn accounts(client: &mut Client) -> Vec<String> {
    let records = client.records(ACCOUNT).unwrap();
    (records.into_iter())
        .filter(|record| record.value().bytes().is_some())
        .map(|record| record.key().name.as_str().to_owned())
        .collect()
}

/// Waits until a process `host`'s daemons start is given `given`.
fn until_given(host: &Host, given: &StartEnvironment) {
    let dir = host.daemons.gateway_dir();
    let until = std::time::Instant::now() + WAIT;
    while StartEnvironment::read(&dir).ok().as_ref() != Some(given) {
        assert!(std::time::Instant::now() < until, "never given {given:?}");
        std::thread::park_timeout(std::time::Duration::from_millis(50));
    }
}
