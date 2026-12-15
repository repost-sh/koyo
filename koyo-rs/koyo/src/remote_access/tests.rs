use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::TestAppContext;
use koyo_agent::harness::Harness;
use koyo_daemon::harnesses::record::{self, Bringing};
use koyo_gateway_control::update::Outcome;
use koyo_gateway_control::{Key, kinds};
use koyo_host::remote::{Held, Refused, Running};

use super::stand_in::{alone, among_three, member, this_build};
use super::*;
use crate::pool_records::{Heard, Said};

#[test]
fn a_device_that_joined_is_said_once_and_none_before_the_first_snapshot_or_of_this_device() {
    let first = alone().unwrap();
    assert_eq!(
        joined(None, &first),
        [],
        "the first snapshot says no one joined"
    );
    let three = among_three().unwrap();
    let said: Vec<String> = (joined(Some(&Listing::of(&first)), &three).iter())
        .map(joining)
        .collect();
    assert_eq!(
        said,
        [
            "koyo-studio joined your devices.",
            "Felipe's iPhone joined your devices.",
            "buildbox joined your devices."
        ]
    );
    assert_eq!(joined(Some(&Listing::of(&three)), &three), [], "said once");
    let mut renewed = alone().unwrap();
    renewed.members = vec![member(9, "koyo-macbook", true, this_build().unwrap())];
    renewed.members[0].this_device = true;
    assert_eq!(
        joined(Some(&Listing::of(&first)), &renewed),
        [],
        "this device, under a new key, isn't news"
    );
}

/// Remote access as the app keeps it, and what it says outside its page, as it's said.
fn hearing(cx: &mut TestAppContext) -> (Entity<RemoteAccess>, Rc<RefCell<Vec<Event>>>) {
    cx.update(crate::test_support::init);
    let access = cx.update(|cx| remote_access(cx));
    let heard = Rc::new(RefCell::new(Vec::new()));
    let hearing = heard.clone();
    cx.update(|cx| {
        cx.subscribe(&access, move |_, event: &Event, _| {
            hearing.borrow_mut().push(event.clone());
        })
        .detach();
    });
    (access, heard)
}

/// The gateway's feed shows `snapshot`.
fn take(snapshot: &Snapshot, cx: &mut TestAppContext) {
    cx.update(|cx| took(Some(snapshot), cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_mac_that_joins_a_pool_says_none_of_its_devices_and_one_that_joins_after_once(
    cx: &mut TestAppContext,
) {
    let (_, heard) = hearing(cx);
    let first = alone().unwrap();
    take(&first, cx);
    let mut joined = among_three().unwrap();
    joined.joins = first.joins + 1;
    take(&joined, cx);
    assert_eq!(
        *heard.borrow(),
        [],
        "the Mac said the devices of the pool it joined joined it"
    );
    let ipad = member(4, "iPad", true, this_build().unwrap());
    let mut with_ipad = joined;
    with_ipad.members.push(ipad.clone());
    take(&with_ipad, cx);
    take(&with_ipad, cx);
    assert_eq!(*heard.borrow(), [Event::Joined(ipad)]);
}

#[gpui_kit::test]
fn a_feed_from_a_gateway_on_no_network_shows_remote_access_off(cx: &mut TestAppContext) {
    let (access, _) = hearing(cx);
    take(&alone().unwrap(), cx);
    let mut off = alone().unwrap();
    off.status.listening = Listening::Off;
    take(&off, cx);
    assert_eq!(access.read_with(cx, |access, _| access.shown().clone()), Shown::Off);
}

#[gpui_kit::test]
fn remote_access_read_as_on_says_so_until_the_feed_lists_its_devices(cx: &mut TestAppContext) {
    let (access, heard) = hearing(cx);
    let on = alone().unwrap();
    let read = |cx: &mut TestAppContext| {
        let state = Ok(State::On(on.status.clone()));
        cx.update(|cx| access.update(cx, |access, cx| access.read_as(state, cx)));
        cx.run_until_parked();
    };
    read(cx);
    assert_eq!(*heard.borrow(), [Event::On]);
    take(&on, cx);
    read(cx);
    assert_eq!(*heard.borrow(), [Event::On], "the feed listed them already");
}

#[gpui_kit::test]
fn an_act_refused_for_the_terminals_it_would_end_answers_them_and_says_nothing_else(
    cx: &mut TestAppContext,
) {
    cx.update(crate::test_support::init);
    let access = cx.update(|cx| remote_access(cx));
    let running = vec![Running {
        name: "build".to_owned(),
        cwd: "/Users/person/koyo".into(),
    }];
    let refused = Refused::TerminalsRun(running.clone());
    let answered = cx.update(|cx| access.update(cx, |access, cx| access.refused(Err(refused), cx)));
    assert_eq!(answered, Some(running));
    assert_eq!(
        cx.read(|cx| access.read(cx).said().map(str::to_owned)),
        None
    );

    let failed = Refused::Failed("The service manager failed.".to_owned());
    let answered = cx.update(|cx| access.update(cx, |access, cx| access.refused(Err(failed), cx)));
    assert_eq!(answered, None);
    assert_eq!(
        cx.read(|cx| access.read(cx).said().map(str::to_owned)),
        Some("The service manager failed.".to_owned())
    );
}

#[gpui_kit::test]
fn a_device_asked_to_update_stands_as_it_ended_until_the_feed_shows_it_back(
    cx: &mut TestAppContext,
) {
    cx.update(crate::test_support::init);
    let access = cx.update(|cx| remote_access(cx));
    let three = among_three().unwrap();
    cx.update(|cx| took(Some(&three), cx));
    let studio = three.members[0].clone();
    assert!(!runs_this_build(&studio.build));
    let ended = |updated: Result<Outcome, String>, cx: &mut TestAppContext| {
        let device = studio.device;
        cx.update(|cx| access.update(cx, |access, cx| access.updated(device, updated, cx)))
    };
    let standing =
        |cx: &mut TestAppContext| cx.read(|cx| access.read(cx).updating(&studio.device).cloned());

    let held = Held {
        terminals: Vec::new(),
        chats: vec!["Fix the login".to_owned()],
    };
    let outcome = Outcome::Held {
        terminals: Vec::new(),
        chats: held.chats.clone(),
    };
    assert_eq!(ended(Ok(outcome), cx), Some(held));
    assert_eq!(standing(cx), None, "held, it stands as it was");

    let why = "Koyo is open on that Mac. Update it there.".to_owned();
    assert_eq!(ended(Err(why.clone()), cx), None);
    assert_eq!(standing(cx), Some(Updating::Failed(why)));

    assert_eq!(ended(Ok(Outcome::Updated), cx), None);
    assert_eq!(standing(cx), Some(Updating::Reconnecting));
    cx.update(|cx| took(Some(&three), cx));
    assert_eq!(
        standing(cx),
        Some(Updating::Reconnecting),
        "still on another build"
    );
    let mut back = three;
    back.members[0].build = this_build().unwrap();
    back.members[0].connected = false;
    cx.update(|cx| took(Some(&back), cx));
    assert_eq!(
        standing(cx),
        Some(Updating::Reconnecting),
        "not connected yet"
    );
    back.members[0].connected = true;
    cx.update(|cx| took(Some(&back), cx));
    assert_eq!(standing(cx), None);
}

#[gpui_kit::test]
fn the_pools_harnesses_are_what_their_records_say_and_nothing_while_the_gateway_is_lost(
    cx: &mut TestAppContext,
) {
    let (access, _) = hearing(cx);
    let had = |version: &str, bringing: Option<Bringing>| Had {
        installed: Some(record::Installed {
            version: Some(version.to_owned()),
        }),
        bringing,
    };
    let said = |name: &str, had: Option<&Had>| Said {
        key: Key {
            kind: kinds::HARNESS,
            name: name.parse().unwrap(),
        },
        bytes: had.map(Had::value),
    };
    let needs = Bringing::Needs {
        to: "2.4.3".to_owned(),
        program: "tar".to_owned(),
    };
    let host = DeviceId::from_bytes([0xbb; 32]);
    let opencode = record::name(&host, Harness::Opencode);
    let held = vec![
        said("aa/claude", Some(&had("2.1.0", None))),
        said(&opencode, Some(&had("2.4.0", Some(needs.clone())))),
    ];
    let heard = |heard: Heard, cx: &mut TestAppContext| {
        access.update(cx, |access, cx| access.heard_harnesses(heard, cx));
    };
    let names = |cx: &mut TestAppContext| -> Vec<String> {
        access.read_with(cx, |access, _| access.harnesses.keys().cloned().collect())
    };
    let bringing = |cx: &mut TestAppContext| {
        access.read_with(cx, |access, _| access.bringing(host, Harness::Opencode).cloned())
    };
    heard(Heard::Held(held), cx);
    assert_eq!(names(cx), ["aa/claude".to_owned(), opencode.clone()]);
    assert_eq!(bringing(cx), Some(needs), "the host's own record says why");
    heard(Heard::Taken(vec![said("aa/claude", Some(&had("2.1.3", None))), said(&opencode, None)]), cx);
    assert_eq!(
        access.read_with(cx, |access, _| access.harnesses.clone()),
        BTreeMap::from([("aa/claude".to_owned(), had("2.1.3", None))]),
        "a removed record, or one gone with its device, is none"
    );
    assert_eq!(bringing(cx), None);
    heard(Heard::Lost, cx);
    assert_eq!(names(cx), Vec::<String>::new());
}
