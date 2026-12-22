//! Each start of the host's app, said to a phone whose exchange is up, and to no gateway: the
//! app's stand-in quits and serves again on the same control folder.

use std::sync::Arc;

use koyo_app_api::rpc::control_folder;
use koyo_app_api::stand_in::{Answer, StandIn};
use koyo_app_api::{ControlError, Scope};
use koyo_gateway_control::Signer as _;

use super::by_hand::{Device, Heard};
use super::door::serving_app;

#[test]
fn a_phone_is_told_each_time_the_hosts_app_starts_and_a_gateway_never() {
    let (alpha, mut app) = serving_app("alpha");
    let phone = Device::new();
    phone.join(&alpha);
    let gateway = Device::keeping_records();
    gateway.join(&alpha);
    let to_phone = phone.exchange(&alpha);
    to_phone.opening(false);
    let to_gateway = gateway.exchange(&alpha);
    to_gateway.opening(true);

    for start in ["second", "third"] {
        app.stop();
        let refuse: Answer = Arc::new(|_| Err(ControlError::internal("it answers nothing")));
        app = StandIn::start(&control_folder(&alpha.root), Scope::DEVICE.to_vec(), refuse).unwrap();
        let heard = to_phone.next();
        assert!(matches!(heard, Heard::AppStarted), "the {start} start: {heard:?}");
    }

    let marker = Device::new();
    marker.join(&alpha);
    loop {
        match to_gateway.next() {
            Heard::Pool(pool) if pool.is_member(&marker.device()) => break,
            Heard::Pool(_) | Heard::Records { .. } => {}
            heard => panic!("a gateway heard {heard:?}"),
        }
    }
}
