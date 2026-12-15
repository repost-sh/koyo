//! The phone's own core (`koyo_phone`, `docs/remote.md` 4, 5.3, 11) against real gateways: it
//! joins with a scanned code, reads the pool and reaches every host of it, the ones it never
//! scanned too; removes a device through a host, which stops and forgets its key and pool, and
//! learns when it is removed itself; shows a host of another wire number behind; keeps its pool
//! across a restart; calls a host that went away again once it is back; and lists the pool it
//! joins with a code under a new count of its joins, which a host's merge doesn't raise.

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use koyo_gateway_control::{
    AskRefused, Behind, DeviceId, Greeting, HEARTBEAT, JoinCode, Release, Service, WIRE, random,
};
use koyo_phone::{Config, Device, DeviceState, Phone, PhoneError, State, Update};

use super::by_hand::{Answer, FakeHost};
use super::{HEARTBEAT as HOSTS_HEARTBEAT, Host, WAIT, ping, release, scratch, wait_until};

/// koyo-phone's phone in a folder of its own under the checkout, removed when dropped, its states
/// read on a channel so that a test waits for each with a deadline.
struct TestPhone {
    phone: Option<Phone>,
    seed: [u8; 32],
    folder: PathBuf,
    states: Receiver<State>,
    /// The latest state read: the first, as the phone started, until another comes.
    last: State,
}

impl TestPhone {
    fn new() -> TestPhone {
        TestPhone::start(random().unwrap(), scratch("phone"))
    }

    fn start(seed: [u8; 32], folder: PathBuf) -> TestPhone {
        let mut config = Config::new(
            folder.join("phone"),
            "phone".parse().unwrap(),
            super::build(),
        );
        assert_eq!(config.heartbeat, HEARTBEAT);
        config.heartbeat = HOSTS_HEARTBEAT;
        let (sent, states) = channel();
        let phone = Phone::start(&seed, config, move |update: &Update| {
            if let Update::State(state) = update {
                let _ = sent.send(state.clone());
            }
        })
        .unwrap();
        let last = states.recv_timeout(WAIT).unwrap();
        TestPhone {
            phone: Some(phone),
            seed,
            folder,
            states,
            last,
        }
    }

    fn phone(&self) -> &Phone {
        self.phone.as_ref().unwrap()
    }

    /// Stops the phone and starts it again, with the same key and folder.
    fn restart(mut self) -> TestPhone {
        drop(self.phone.take());
        TestPhone::start(self.seed, std::mem::take(&mut self.folder))
    }

    /// Joins `host`'s pool with a code it shows, as a phone scans it.
    fn join(&self, host: &Host) {
        let scanned: JoinCode = format!("{:#}", host.code()).parse().unwrap();
        self.phone().join(&scanned).unwrap();
    }

    fn device(&self) -> DeviceId {
        self.phone().device()
    }

    /// States until one, the latest read included, where `condition` holds.
    fn until(&mut self, what: &str, condition: impl Fn(&State) -> bool) -> &State {
        while !condition(&self.last) {
            self.last = self
                .states
                .recv_timeout(WAIT)
                .unwrap_or_else(|error| panic!("{what} didn't happen within {WAIT:?}: {error}"));
        }
        &self.last
    }

    /// The pool file the phone keeps.
    fn saved(&self) -> PathBuf {
        self.folder.join("phone").join("pool.json")
    }
}

impl Drop for TestPhone {
    fn drop(&mut self) {
        drop(self.phone.take());
        if !self.folder.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

/// `device` among the devices of `state`.
fn device_in(state: &State, device: DeviceId) -> Option<&Device> {
    match state {
        State::Member { devices, .. } => devices.iter().find(|known| known.key == device),
        State::Alone | State::Removed => None,
    }
}

/// How `device` stands in `state`; `None` when it isn't listed.
fn stands(state: &State, device: DeviceId) -> Option<DeviceState> {
    device_in(state, device).map(|known| known.state.clone())
}

/// The count of the phone's own joins `state` lists the pool under; `None` in no pool.
fn joins(state: &State) -> Option<u64> {
    match state {
        State::Member { joins, .. } => Some(*joins),
        State::Alone | State::Removed => None,
    }
}

fn connected(state: &State, hosts: &[DeviceId]) -> bool {
    hosts
        .iter()
        .all(|host| stands(state, *host) == Some(DeviceState::Connected))
}

#[test]
fn a_phone_joins_with_a_scanned_code_and_reaches_a_host_it_never_scanned() {
    let alpha = Host::start("alpha");
    let (beta, terminals) = Host::serving("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let mut phone = TestPhone::new();
    assert_eq!(phone.last, State::Alone);
    phone.join(&alpha);
    let me = phone.device();
    let hosts = [alpha.device(), beta.device()];
    let state = phone.until("both hosts connected", |state| connected(state, &hosts));
    let itself = device_in(state, me).unwrap();
    assert_eq!(
        (itself.name.as_str(), itself.address, &itself.state),
        ("phone", None, &DeviceState::ThisDevice)
    );
    assert_eq!(
        device_in(state, beta.device()).unwrap().address,
        Some(beta.address())
    );
    wait_until("both hosts list the phone, connected", || {
        [&alpha, &beta]
            .iter()
            .all(|host| host.member(me).is_some_and(|member| member.connected))
    });

    let mut pipe = phone
        .phone()
        .open(beta.device(), Service::Terminals)
        .unwrap();
    let mut served = terminals.next();
    pipe.set_read_timeout(Some(WAIT)).unwrap();
    served.set_read_timeout(Some(WAIT)).unwrap();
    ping(&mut pipe, &mut served);
    let mut got = [0u8; 4];
    served.write_all(b"pong").unwrap();
    pipe.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"pong");
}

#[test]
fn a_phone_removes_a_device_through_a_host_and_learns_when_it_is_removed() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    let gamma = Host::start("gamma");
    beta.join(&alpha);
    gamma.join(&alpha);
    let mut phone = TestPhone::new();
    phone.join(&alpha);
    let hosts = [alpha.device(), beta.device(), gamma.device()];
    phone.until("all three hosts connected", |state| {
        connected(state, &hosts)
    });

    let made_up = DeviceId::from_bytes([42; 32]);
    assert_eq!(
        phone.phone().remove(made_up),
        Err(PhoneError::Asked(AskRefused::UnknownDevice(made_up)))
    );
    let gamma_key = gamma.device();
    phone.phone().remove(gamma_key).unwrap();
    assert!(
        device_in(&phone.phone().state(), gamma_key).is_none(),
        "the phone still lists the device it removed"
    );
    wait_until("gamma stops once removed", || !gamma.is_running());
    assert!(!gamma.dir.key().exists(), "gamma kept its key");
    assert!(!gamma.dir.pool().exists(), "gamma kept its pool");
    assert!(alpha.member(gamma_key).is_none() && beta.member(gamma_key).is_none());

    assert!(phone.saved().exists());
    beta.client().remove(phone.device()).unwrap();
    phone.until("the phone knows it was removed", |state| {
        *state == State::Removed
    });
    assert!(!phone.saved().exists(), "the removed phone kept its pool");
    let me = phone.device();
    wait_until("no host lists the phone", || {
        alpha.member(me).is_none() && beta.member(me).is_none()
    });
}

#[test]
fn a_host_of_another_wire_number_is_shown_behind_until_a_call_agrees() {
    let alpha = Host::start("alpha");
    let named = |text: &str| text.parse::<Release>().unwrap();
    let member = FakeHost::join(
        &alpha,
        Answer::Greeting(Greeting {
            wire: WIRE + 1,
            release: named("99.0"),
        }),
    );
    let key = member.key();
    let mut phone = TestPhone::new();
    phone.join(&alpha);
    let ahead = Some(DeviceState::Behind(Behind::ThisDevice {
        needs: named("99.0"),
    }));
    phone.until("the phone behind the member", |state| {
        stands(state, key) == ahead
    });

    member.answer(Answer::Greeting(Greeting {
        wire: WIRE - 1,
        release: named("0.1"),
    }));
    let behind = Some(DeviceState::Behind(Behind::ThatDevice { needs: release() }));
    phone.until("the member behind the phone", |state| {
        stands(state, key) == behind
    });

    member.answer(Answer::Admit);
    phone.until("a call that agrees", |state| {
        !matches!(stands(state, key), Some(DeviceState::Behind(_)) | None)
    });
}

#[test]
fn a_phone_keeps_its_pool_across_a_restart_and_calls_a_host_again_once_it_is_back() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let mut phone = TestPhone::new();
    phone.join(&alpha);
    let hosts = [alpha.device(), beta.device()];
    phone.until("both hosts connected", |state| connected(state, &hosts));

    let mut phone = phone.restart();
    assert!(
        hosts
            .iter()
            .all(|host| device_in(&phone.last, *host).is_some()),
        "the phone started again without the pool it kept: {:?}",
        phone.last
    );
    phone.until("both hosts connected again, with no code", |state| {
        connected(state, &hosts)
    });

    let address = alpha.address();
    alpha.stop();
    phone.until("alpha offline", |state| {
        stands(state, hosts[0]) == Some(DeviceState::Offline)
    });
    let gone = TcpListener::bind(address).unwrap();
    gone.set_nonblocking(true).unwrap();
    wait_until("the phone calls alpha's address and gets no hello", || {
        gone.accept().is_ok()
    });
    drop(gone);
    alpha.launch(address.port());
    phone.until("alpha connected again", |state| connected(state, &hosts));
}

#[test]
fn the_pool_a_phone_joins_comes_under_a_new_count_and_a_hosts_merge_under_the_same() {
    let alpha = Host::start("alpha");
    let gamma = Host::start("gamma");
    let beta = Host::start("beta");
    let mut phone = TestPhone::new();
    phone.join(&alpha);
    let alpha_key = alpha.device();
    let first = joins(phone.until("alpha listed", |state| {
        device_in(state, alpha_key).is_some()
    }));

    phone.join(&gamma);
    let gamma_key = gamma.device();
    let joined = phone
        .until("gamma listed", |state| {
            device_in(state, gamma_key).is_some()
        })
        .clone();
    assert!(
        joins(&joined).is_some() && joins(&joined) != first,
        "the pool the phone joined is listed under the count before: {joined:?}"
    );

    phone.join(&gamma);
    assert_eq!(
        joins(&phone.phone().state()),
        joins(&joined),
        "a member's join raised the count"
    );
    beta.join(&gamma);
    let beta_key = beta.device();
    let merged = phone.until("beta listed", |state| device_in(state, beta_key).is_some());
    assert_eq!(
        joins(merged),
        joins(&joined),
        "a host's merge raised the count"
    );
}
