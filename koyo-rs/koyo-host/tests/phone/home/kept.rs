//! The home the phone kept in its folder: a phone starting with its Mac out of reach shows the
//! home it handed on last at once, and it stays as it was, rows and spaces in their order, once
//! the Mac answers the same, until the Mac changes something; what the Mac says once reached
//! replaces what was kept.

use koyo_phone::{Answer, DeviceState, Request, Update};

use super::super::standing;
use super::super::{TestPhone, homes};
use super::{Arranged, arrangement, state_where};

#[test]
fn a_phone_starting_with_its_mac_out_of_reach_shows_the_home_it_kept_and_it_stays_as_kept() {
    let mut arranged = Arranged::new();
    let first = arranged.first();
    let host = arranged.host;
    let port = arranged.alpha.port().unwrap();
    let (seed, root, unread) = arranged.phone.stop();
    let last = unread.iter().rev().find_map(homes::of).unwrap_or(&first);
    arranged.alpha.stop_gateway().unwrap();
    arranged.phone = TestPhone::start(seed, root);
    let kept = arranged.phone.until("the home kept", |update| homes::of(update).cloned());
    assert_eq!(kept, *last, "the home kept isn't the one handed on last");

    arranged.alpha.start_gateway(port).unwrap();
    let unmoved = |update: &Update| {
        if let Some(home) = homes::of(update) {
            let (now, was) = (arrangement(home), arrangement(&kept));
            assert_eq!(now, was, "the home moved as the Mac answered what it had said");
        }
    };
    arranged.phone.until("the Mac reached", |update| {
        unmoved(update);
        state_where(update, |state| standing(state, host) == Some(DeviceState::Connected))
    });
    assert_eq!(arranged.phone.phone().request(Request::Home { host }), Ok(Answer::Done));
    let site = arranged.alpha.project("site").unwrap();
    arranged.phone.until("the project the Mac added once reached", |update| {
        let listed = homes::of(update).and_then(|home| homes::at(home, &site));
        if listed.is_none() {
            unmoved(update);
        }
        listed.map(drop)
    });
}

#[test]
fn what_the_mac_says_once_reached_replaces_the_home_the_phone_kept() {
    let mut arranged = Arranged::new();
    arranged.first();
    let host = arranged.host;
    let (seed, root, _) = arranged.phone.stop();
    arranged.mac.as_ref().unwrap().split_here();
    arranged.phone = TestPhone::start(seed, root);
    let kept = arranged.phone.until("the home kept", |update| homes::of(update).cloned());
    assert!(arranged.whole(&kept), "the home kept isn't the one handed on last: {kept:#?}");
    assert_eq!(arranged.phone.phone().request(Request::Home { host }), Ok(Answer::Done));
    let handle = arranged.handle.clone();
    arranged.phone.until("the home as the Mac lays it out now", |update| {
        let home = homes::of(update)?;
        let split = (homes::sessions(home).into_iter())
            .any(|(session, to_group)| homes::is_terminal(session, &handle) && !to_group);
        split.then_some(())
    });
}