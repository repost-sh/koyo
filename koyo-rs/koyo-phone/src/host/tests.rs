//! The phone's connection to a host as its network drops it: dialed again at once once it lasted,
//! and after a heartbeat when it didn't; one that falls silent taken for out of reach a few beats
//! later, by itself; and as the hosts are to be reached again, one gone without a word replaced
//! though no keepalive said so, one that answers kept, and a host out of reach dialed whatever its
//! keeper waits.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use koyo_pool_api::{DeviceId, KeyPair};
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use koyo_rpc::channel::silence::BEATS;

use super::{Reach, check, connect, keep, reconnect};
use crate::fixtures::{MAC_SEED, shared_at};
use crate::follows::{self, Followed};
use crate::home::Part;
use crate::shared::Shared;
use crate::state::{DeviceState, State};

mod door;

use door::Door;

/// How long anything a test waits for may take: less than a keepalive, or a heartbeat of
/// [`LONG`].
const WAIT: Duration = Duration::from_secs(10);
/// A heartbeat no test waits out.
const LONG: Duration = Duration::from_secs(60);

/// A phone and the one Mac of its pool, whose connection it keeps.
struct Pair {
    phone: Arc<Shared>,
    mac: DeviceId,
    door: Door,
    _going: Sender<()>,
}

impl Pair {
    /// The phone whose heartbeat is `heartbeat`, its first connection to the Mac up.
    fn connected(folder: &str, heartbeat: Duration) -> Pair {
        let door = Door::of(&KeyPair::from_seed(&MAC_SEED).unwrap());
        let (phone, mac, going) = shared_at(folder, door.address, heartbeat);
        keep(&phone, mac);
        let pair = Pair {
            phone,
            mac,
            door,
            _going: going,
        };
        pair.reached(1);
        pair
    }

    /// Waits for the Mac's connection numbered `number`: how long that took.
    fn reached(&self, number: u64) -> Duration {
        self.until(|pair| pair.phone.connections.number_up(&pair.mac) == Some(number))
    }

    /// Waits until `holds`: how long that took.
    fn until(&self, holds: impl Fn(&Pair) -> bool) -> Duration {
        let since = Instant::now();
        while !holds(self) {
            assert!(since.elapsed() < WAIT, "it didn't happen within {WAIT:?}");
            std::thread::park_timeout(Duration::from_millis(1));
        }
        since.elapsed()
    }
}

#[test]
fn a_connection_that_ends_is_dialed_again_at_once_unless_it_didnt_last() {
    let heartbeat = Duration::from_secs(1);
    let pair = Pair::connected("host-cut", heartbeat);
    pair.door.cut();
    let waited = pair.reached(2);
    assert!(
        waited > heartbeat / 2,
        "one that didn't last was dialed again after {waited:?}"
    );
    std::thread::park_timeout(heartbeat + heartbeat / 10);
    pair.door.cut();
    let waited = pair.reached(3);
    assert!(
        waited < heartbeat / 2,
        "one that lasted was dialed again after {waited:?}"
    );
}

/// The app shows the hosts as the phone starts, before any dial of one could answer.
#[test]
fn a_host_not_dialed_yet_is_being_called_and_not_out_of_reach() {
    let door = Door::of(&KeyPair::from_seed(&MAC_SEED).unwrap());
    let (phone, mac, _going) = shared_at("host-undialed", door.address, LONG);
    let State::Member { devices, .. } = phone.state() else {
        panic!("the phone is in a pool");
    };
    let host = devices.iter().find(|device| device.key == mac).unwrap();
    assert_eq!(host.state, DeviceState::Reconnecting);
}

#[test]
fn a_host_whose_connection_falls_silent_is_out_of_reach_a_few_beats_later() {
    let beat = Duration::from_millis(200);
    let pair = Pair::connected("host-dead-wire", beat);
    std::thread::park_timeout(beat * (BEATS + 3));
    let connected = |pair: &Pair| pair.phone.connections.number_up(&pair.mac) == Some(1);
    assert!(connected(&pair), "an idle one that answers stays");
    pair.door.open(false);
    pair.door.silence();
    let told = pair.until(|pair| !connected(pair));
    assert!(told > beat * (BEATS - 1), "it was given up after {told:?}");
    assert!(told < beat * (BEATS + 3), "it was given up after {told:?}");
    pair.until(|pair| pair.phone.connections.reach(&pair.mac) == Reach::Unreached);
    pair.door.open(true);
    pair.reached(2);
}

#[test]
fn a_connection_gone_without_a_word_is_replaced_as_the_hosts_are_reached_again() {
    let pair = Pair::connected("host-silent", LONG);
    pair.door.silence();
    reconnect(&pair.phone);
    pair.reached(2);
}

/// What was asked on a connection gone is told as the next one answers it: nothing says it failed,
/// as nothing says the connection was another.
#[test]
fn a_list_asked_for_on_a_connection_gone_is_asked_for_on_the_one_in_its_place() {
    let pair = Pair::connected("host-asked", LONG);
    let ask = || follows::ask(&pair.phone, &Followed::Part(pair.mac, Part::Projects)).unwrap();
    pair.door.silence();
    let asked = ask();
    std::thread::park_timeout(Duration::from_millis(100));
    reconnect(&pair.phone);
    let told = asked.recv_timeout(WAIT).unwrap();
    assert_eq!(pair.phone.connections.number_up(&pair.mac), Some(2));
    assert_eq!(
        told,
        ask().recv_timeout(WAIT).unwrap(),
        "it's told as the connection gone had it"
    );
}

#[test]
fn a_connection_that_answers_stays_as_the_hosts_are_reached_again() {
    let pair = Pair::connected("host-answers", LONG);
    let up = connect(&pair.phone, pair.mac).unwrap();
    assert!(check(&pair.phone, pair.mac, &up));
    assert_eq!(pair.phone.connections.number_up(&pair.mac), Some(1));
}

/// A chat's rows coming over a slow network: what the host answers waits its turn behind them, and
/// another connection is made sooner.
#[test]
fn a_connection_busy_with_a_large_answer_stays_as_the_hosts_are_reached_again() {
    let pair = Pair::connected("host-busy", LONG);
    let up = connect(&pair.phone, pair.mac).unwrap();
    pair.door.slow();
    let mut client = PoolServiceClient::new(up.channel.clone());
    let runtime = koyo_rpc::runtime().unwrap();
    let mut pieces = runtime
        .block_on(client.read_contents(pb::ReadContentsRequest::default()))
        .unwrap()
        .into_inner();
    let mut piece = || runtime.block_on(pieces.message()).unwrap();
    assert!(piece().is_some());
    assert!(check(&pair.phone, pair.mac, &up), "it was replaced");
    assert_eq!(pair.phone.connections.number_up(&pair.mac), Some(1));
    assert!(piece().is_some(), "what it was sending goes on");
}

#[test]
fn a_host_out_of_reach_is_dialed_at_once_as_the_hosts_are_reached_again() {
    let pair = Pair::connected("host-away", LONG);
    pair.door.open(false);
    pair.door.cut();
    pair.until(|pair| pair.phone.connections.reach(&pair.mac) == Reach::Calling);
    pair.door.open(true);
    reconnect(&pair.phone);
    pair.reached(2);
}

/// A phone that wakes before its network does is told twice: as the app is back, when no dial goes
/// through yet, and as the network is there.
#[test]
fn a_connection_gone_is_dialed_again_as_the_network_comes_after_the_app_is_back() {
    let pair = Pair::connected("host-network-late", LONG);
    pair.door.open(false);
    pair.door.silence();
    reconnect(&pair.phone);
    pair.until(|pair| pair.door.refused());
    pair.door.open(true);
    reconnect(&pair.phone);
    pair.reached(2);
}
