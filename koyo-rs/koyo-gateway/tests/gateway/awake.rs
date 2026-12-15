//! The option to stay awake while plugged in (`docs/remote.md` 7.4, 10.1): a Mac's, off until it
//! is set, kept in the gateway's folder; on Linux it isn't there.

use super::Host;

#[cfg(target_os = "macos")]
#[test]
fn the_option_to_stay_awake_is_off_at_first_and_survives_a_restart() {
    let alpha = Host::start("alpha");
    assert_eq!(alpha.status().stay_awake, Some(false));
    alpha.client().stay_awake(true).unwrap();
    assert_eq!(alpha.status().stay_awake, Some(true));
    alpha.stop();
    alpha.launch(0);
    assert_eq!(
        alpha.status().stay_awake,
        Some(true),
        "the option didn't survive a restart"
    );
    alpha.client().stay_awake(false).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn linux_has_no_option_to_stay_awake() {
    use koyo_pool_api::failure::ErrorCode;

    let alpha = Host::start("alpha");
    assert_eq!(alpha.status().stay_awake, None);
    let refused = alpha.client().stay_awake(true);
    assert!(
        refused.as_ref().is_err_and(|failure| failure.code == ErrorCode::NoStayAwake),
        "Linux took the option: {refused:?}"
    );
}
