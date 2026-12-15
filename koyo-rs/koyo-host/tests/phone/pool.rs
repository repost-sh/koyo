//! The phone on the front door: it joins a host by the code the host writes, typed as a person
//! types it, and is a member there; a wrong code is said in the host's words; a host that
//! removes it is believed, at once on the exchange while it's connected, and by the handshake
//! the host refuses once a phone that was away is back; and its terminals, chats, worktrees and
//! the Mac's layout ride its one connection to the host, which ends them all at once as the
//! host's gateway stops, the host then offline, and brings them all back as it starts.

use std::cell::Cell;

use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::{Answer, DeviceState, PhoneError, Request, Service, ServiceState, State, Update};
use koyo_pool_api::failure::ErrorCode;

use super::host::Host;
use super::layouts::{layout_where, main_checkout};
use super::mac::MacApp;
use super::{TestPhone, WAIT, started, stands};

/// How `device` stands in `state`; `None` when it isn't listed.
fn standing(state: &State, device: DeviceId) -> Option<DeviceState> {
    let State::Member { devices, .. } = state else {
        return None;
    };
    (devices.iter())
        .find(|listed| listed.key == device)
        .map(|listed| listed.state.clone())
}

/// Whether `host`'s gateway lists `device` among the pool's members.
fn lists(host: &Host, device: DeviceId) -> bool {
    let members = host.gateway().unwrap().members().unwrap();
    members.iter().any(|member| member.device == device)
}

/// The phone joins `host` with the code it writes now, and waits for it connected.
fn joined(phone: &TestPhone, host: &Host) -> DeviceId {
    let typed = host.code(WAIT).unwrap().to_string();
    let answered = phone.phone().request(Request::Join { code: typed });
    assert_eq!(answered, Ok(Answer::Done));
    let device = host.device().unwrap();
    phone.until_state("the host connected", |state| {
        standing(state, device) == Some(DeviceState::Connected)
    });
    device
}

#[test]
fn a_phone_joins_by_the_code_a_host_writes_typed_and_is_a_member_there() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    let host = joined(&phone, &alpha);
    let me = phone.phone().device();
    let State::Member { devices, .. } = phone.phone().state() else {
        panic!("the phone isn't a member of the pool it joined");
    };
    let mut listed: Vec<DeviceId> = devices.iter().map(|device| device.key).collect();
    listed.sort();
    let mut pool = vec![me, host];
    pool.sort();
    assert_eq!(listed, pool, "the phone lists another pool than its host's");
    assert!(lists(&alpha, me), "the host doesn't list the phone it admitted");
}

#[test]
fn a_wrong_code_is_said_in_the_hosts_words_and_joins_nothing() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    let code = alpha.code(WAIT).unwrap();
    let other = if code.secret.digits() == "00000000" {
        "11111111"
    } else {
        "00000000"
    };
    let wrong = format!("{} {other}", code.address);
    let answered = phone.phone().request(Request::Join { code: wrong });
    let Err(PhoneError::Refused(failure)) = &answered else {
        panic!("a wrong code was answered {answered:?}");
    };
    assert_eq!(failure.code, ErrorCode::CodeRefused);
    let said: serde_json::Value = serde_json::from_str(&outcome(&answered)).unwrap();
    assert_eq!(said["says"], "That code didn't work.");
    assert_eq!(phone.phone().state(), State::Alone);
    let typed = format!("{} {}", code.address, code.secret.digits());
    assert_eq!(
        phone.phone().request(Request::Join { code: typed }),
        Ok(Answer::Done),
        "the right code didn't join after a wrong one"
    );
}

#[test]
fn a_phone_its_host_removes_says_so_at_once_while_connected() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    joined(&phone, &alpha);
    let me = phone.phone().device();
    alpha.gateway().unwrap().remove_device(me).unwrap();
    phone.until_state("the phone removed", |state| *state == State::Removed);
    assert!(
        !phone.root.join("phone").join("pool.json").exists(),
        "the removed phone kept its pool"
    );
}

#[test]
fn a_phone_removed_while_away_is_refused_its_key_and_says_so_once_back() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    joined(&phone, &alpha);
    let me = phone.phone().device();
    let (seed, root) = phone.stop();
    alpha.gateway().unwrap().remove_device(me).unwrap();
    assert!(!lists(&alpha, me), "the host lists the phone it removed");

    let phone = TestPhone::start(seed, root);
    phone.until_state("the phone back and removed", |state| *state == State::Removed);
}

#[test]
fn a_phones_services_ride_one_connection_that_ends_them_all_and_brings_them_all_back() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    let host = joined(&phone, &alpha);
    let (project, worktree) = main_checkout(&phone, &alpha, host);
    let _mac = MacApp::start(&alpha.data(), &project).unwrap();
    let followed = (host, &worktree);
    let laid_out = Request::Layout {
        host,
        worktree: worktree.clone(),
    };
    assert_eq!(phone.phone().request(laid_out), Ok(Answer::Done));
    layout_where(&phone, followed, "the Mac's layout", |layout| layout.is_some());
    let asked = |phone: &TestPhone| {
        let threads = phone.phone().request(Request::Threads { host });
        let terminals = phone.phone().request(Request::Terminals {
            host,
            worktree: None,
        });
        (threads, terminals)
    };
    let (threads, terminals) = asked(&phone);
    assert!(matches!(threads, Ok(Answer::Threads(_))), "{threads:?}");
    assert!(matches!(terminals, Ok(Answer::Terminals(_))), "{terminals:?}");
    let every = [
        Service::Terminals,
        Service::Chats,
        Service::Workspace,
        Service::App,
    ];
    let all_online = |state: &State| {
        (every.iter()).all(|service| stands(state, host, *service) == Some(ServiceState::Online))
    };
    let state = phone.phone().state();
    assert!(all_online(&state), "not all four online: {state:?}");

    let port = alpha.port().unwrap();
    alpha.stop_gateway().unwrap();
    phone.until_state("the host reconnecting", |state| {
        standing(state, host) == Some(DeviceState::Reconnecting)
    });
    phone.until_state("the host offline", |state| {
        standing(state, host) == Some(DeviceState::Offline)
    });
    let (threads, terminals) = asked(&phone);
    assert!(
        matches!(threads, Err(PhoneError::Service { .. }))
            && matches!(terminals, Err(PhoneError::Service { .. })),
        "a host offline answered {threads:?} and {terminals:?}"
    );

    alpha.start_gateway(port).unwrap();
    phone.until_state("the host connected again", |state| {
        standing(state, host) == Some(DeviceState::Connected)
    });
    let (laid_out, listed) = (Cell::new(false), Cell::new(false));
    phone.until("the Mac's layout and the project back", |update| {
        match update {
            Update::Layout {
                host: of,
                layout: Some(_),
                ..
            } if *of == host => laid_out.set(true),
            Update::Projects(projects)
                if (projects.iter().flat_map(|shown| &shown.worktrees))
                    .any(|shown| shown.checkout.path == project) =>
            {
                listed.set(true);
            }
            _ => {}
        }
        (laid_out.get() && listed.get()).then_some(())
    });
    let (threads, terminals) = asked(&phone);
    assert!(matches!(threads, Ok(Answer::Threads(_))), "{threads:?}");
    assert!(matches!(terminals, Ok(Answer::Terminals(_))), "{terminals:?}");
    let state = phone.phone().state();
    assert!(all_online(&state), "not all four online again: {state:?}");
}
