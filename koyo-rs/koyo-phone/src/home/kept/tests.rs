use koyo_pool_api::{Build, kept};

use super::{Cache, Cached, Saving, Writing, file, forget_kept, load, write_on};
use crate::fixtures::{build, shared};

/// What the phone of `build` keeps of the Mac `mac`, which answered nothing yet.
fn of_mac(build: Build, mac: koyo_pool_api::DeviceId) -> Cache {
    let cached = Cached {
        key: mac,
        projects: None,
        threads: None,
        terminals: None,
        tabs: None,
        sidebar: None,
    };
    Cache::new(build, vec![cached], Vec::new())
}

#[test]
fn the_home_kept_by_this_build_is_taken_as_the_phone_starts_and_another_builds_is_removed() {
    let (phone, mac, _going) = shared("kept-builds");
    let path = file(&phone.config.folder);
    kept::save(&path, &of_mac(build(), mac)).unwrap();
    load(&phone);
    assert!(phone.home.taken.lock().has(&mac), "this build's home isn't taken");

    let (phone, mac, _going) = shared("kept-builds");
    let other = Build {
        release: "0.9.0".parse().unwrap(),
        ..build()
    };
    kept::save(&path, &of_mac(other, mac)).unwrap();
    load(&phone);
    assert!(!phone.home.taken.lock().has(&mac), "another build's home was taken");
    assert!(!path.exists(), "another build's home stayed");

    std::fs::write(&path, "{ \"format\": 99 }").unwrap();
    load(&phone);
    assert!(!path.exists(), "a home of another format stayed");
}

#[test]
fn changes_to_the_home_gather_but_for_a_host_that_left_and_a_pool_forgotten() {
    let writing = Writing::default();
    writing.write(Saving::Gather);
    assert!(writing.gathers(), "a home handed on is written at once");
    writing.write(Saving::Write);
    writing.write(Saving::Gather);
    assert!(!writing.gathers(), "a host that left waits for a home handed on after");
    writing.write(Saving::Forget);
    writing.write(Saving::Gather);
    assert!(!writing.gathers(), "the pool forgotten waits");
}

#[test]
fn the_home_is_written_as_handed_on_and_forgotten_with_the_pool() {
    let (phone, mac, _going) = shared("kept-written");
    let path = file(&phone.config.folder);
    let writer = write_on(&phone).unwrap();
    *phone.home.taken.lock() = super::Taken::of_cache(of_mac(build(), mac));
    crate::home::keep(&phone);
    writer.finish(&phone);
    let (again, _, _still) = shared("kept-written-again");
    std::fs::copy(&path, file(&again.config.folder)).unwrap();
    load(&again);
    assert!(again.home.taken.lock().has(&mac), "what was written isn't read back");

    let writer = write_on(&phone).unwrap();
    forget_kept(&phone);
    crate::home::keep(&phone);
    writer.finish(&phone);
    assert!(!path.exists(), "a home handed on as the pool was forgotten was written after");
}
