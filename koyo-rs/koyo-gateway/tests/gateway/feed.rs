//! The feed (`docs/remote.md` 10.1): the gateway's whole state when a client starts watching it,
//! then the whole again on every change, a member joining, connecting, dropping and being
//! removed, and the option to stay awake; and the pool this device's own join with a code
//! brought, listed under a new count of its joins, which nothing else raises.

use super::{Feed, Host, member_in};

#[test]
fn the_feed_sends_the_whole_state_then_again_on_every_change() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    let beta_key = beta.device();
    let mut feed = Feed::of(&alpha);
    assert_eq!(feed.last.status, alpha.status());
    assert_eq!(feed.last.members, alpha.members());

    beta.join(&alpha);
    let joined = feed.next("beta's join");
    assert!(
        member_in(joined, beta_key).is_some(),
        "the snapshot after the join lacks beta: {joined:?}"
    );
    feed.until("beta connected", |snapshot| {
        member_in(snapshot, beta_key).is_some_and(|member| member.connected)
    });

    beta.stop();
    feed.until("beta dropped", |snapshot| {
        member_in(snapshot, beta_key).is_some_and(|member| !member.connected)
    });

    alpha.client().remove(beta_key).unwrap();
    let removed = feed.next("beta's removal");
    assert!(
        member_in(removed, beta_key).is_none(),
        "beta is still listed: {removed:?}"
    );
    assert_eq!(removed.members, alpha.members());

    #[cfg(target_os = "macos")]
    {
        assert_eq!(feed.last.status.stay_awake, Some(false));
        alpha.client().stay_awake(true).unwrap();
        assert_eq!(feed.next("the option on").status.stay_awake, Some(true));
        alpha.client().stay_awake(false).unwrap();
        assert_eq!(feed.next("the option off").status.stay_awake, Some(false));
    }
    #[cfg(target_os = "linux")]
    assert_eq!(feed.last.status.stay_awake, None);
}

#[test]
fn the_pool_a_gateway_joins_comes_under_a_new_count_and_nothing_else_raises_it() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    let gamma = Host::start("gamma");
    let alpha_key = alpha.device();
    let alphas = Feed::of(&alpha).last.joins;
    let mut feed = Feed::of(&beta);
    let before = feed.last.joins;

    beta.join(&alpha);
    let joined = feed.until("alpha listed", |snapshot| {
        member_in(snapshot, alpha_key).is_some()
    });
    assert_ne!(
        joined.joins, before,
        "the pool beta joined is listed under the count before: {joined:?}"
    );
    let after = joined.joins;

    beta.join(&alpha);
    assert_eq!(
        Feed::of(&beta).last.joins,
        after,
        "a member's join raised the count"
    );
    gamma.join(&alpha);
    let gamma_key = gamma.device();
    let merged = feed.until("gamma listed", |snapshot| {
        member_in(snapshot, gamma_key).is_some()
    });
    assert_eq!(merged.joins, after, "a merge from a link raised the count");
    assert_eq!(
        Feed::of(&alpha).last.joins,
        alphas,
        "devices that joined alpha raised alpha's count"
    );
}
