//! The developer folder `DEVELOPER_DIR` names, taken by an absolute path alone: the app works in
//! its data folder (`koyo_daemon::work_in`), and Xcode's tools would find a relative one from
//! wherever each is started. The only test in its binary, as it sets the environment the whole
//! process reads.

use std::path::PathBuf;

use koyo_device_wire::developer_dir;

#[test]
fn a_relative_developer_folder_is_refused_an_absolute_one_is_itself_and_an_empty_one_none() {
    // SAFETY: the only test in this binary, so no other thread reads the environment.
    unsafe { std::env::set_var("DEVELOPER_DIR", "Xcode.app/Contents/Developer") };
    let relative = developer_dir();
    assert!(relative.is_err(), "a relative folder is taken: {relative:?}");

    let absolute = "/Applications/Xcode.app/Contents/Developer";
    // SAFETY: the only test in this binary, so no other thread reads the environment.
    unsafe { std::env::set_var("DEVELOPER_DIR", absolute) };
    assert_eq!(developer_dir(), Ok(Some(PathBuf::from(absolute))));

    // SAFETY: the only test in this binary, so no other thread reads the environment.
    unsafe { std::env::set_var("DEVELOPER_DIR", "") };
    assert_eq!(developer_dir(), Ok(None), "an empty one is unset, as Xcode's tools take it");
}
