use koyo_pool_api::DeviceId;
use koyo_workspace_api::{self as workspace, Key};

use super::list::OneList;
use super::{Held, Project, Worktree};
use crate::fixtures::{answered, hosts, worktree};

/// The remote of the repository every host here clones, which names it too.
const KOYO: &str = "koyo";

/// The repository every host here clones, by its remote.
fn koyo() -> Key {
    Key::Remote {
        remote: KOYO.to_owned(),
    }
}

/// The pool's one list, `one`, once it took what `held` lists now of each host here.
fn list(one: &mut OneList, held: &Held) -> Vec<Project> {
    let (mac, buildbox) = hosts();
    for host in [mac, buildbox] {
        if let Some(listed) = held.listing(&host) {
            one.take(host, listed);
        }
    }
    one.list().to_vec()
}

/// `host`'s copy of `worktree`, as the list shows it.
fn on(host: DeviceId, worktree: &workspace::Worktree) -> Worktree {
    Worktree::of(host, worktree.clone(), KOYO)
}

#[test]
fn two_hosts_listing_one_key_give_one_project_with_both_worktrees_each_with_its_host() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let mut one = OneList::default();
    let here = worktree("w-main", "/Users/me/koyo", "main", 0);
    let there = worktree("w-fix", "/home/me/.koyo/worktrees/koyo/fix", "fix", 1);
    answered(
        &mut held,
        buildbox,
        &[("/home/me/.koyo/repos/koyo.git", KOYO, &[&there])],
    );
    answered(&mut held, mac, &[("/Users/me/koyo", KOYO, &[&here])]);
    assert_eq!(
        list(&mut one, &held),
        [Project {
            key: koyo(),
            name: KOYO.to_owned(),
            worktrees: vec![on(mac, &here), on(buildbox, &there)],
        }]
    );
}

#[test]
fn a_host_that_cant_be_reached_keeps_its_rows_as_last_listed_and_one_removed_takes_them() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let mut one = OneList::default();
    let main = worktree("w-main", "/Users/me/koyo", "main", 0);
    let fix = worktree("w-fix", "/home/me/koyo-fix", "fix", 0);
    answered(&mut held, mac, &[("/Users/me/koyo", KOYO, &[&main])]);
    answered(&mut held, buildbox, &[("/home/me/koyo", KOYO, &[&fix])]);
    let side = worktree("w-side", "/Users/me/koyo-side", "side", 0);
    let both = vec![main.clone(), side.clone()];
    assert!(held.told_worktrees(mac, "/Users/me/koyo".into(), both));
    assert_eq!(
        list(&mut one, &held)[0].worktrees,
        [on(mac, &main), on(mac, &side), on(buildbox, &fix)],
        "the host not heard from since lost its rows"
    );
    assert!(held.forget(&buildbox));
    one.forget(buildbox);
    assert_eq!(list(&mut one, &held)[0].worktrees, [on(mac, &main), on(mac, &side)]);
}

#[test]
fn a_worktree_that_moved_shows_once_on_its_new_host() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let mut one = OneList::default();
    let left = worktree("w-fix", "/Users/me/.koyo/worktrees/koyo/fix", "fix", 0);
    let arrived = worktree("w-fix", "/home/me/.koyo/worktrees/koyo/fix", "fix", 1);
    answered(&mut held, buildbox, &[("/home/me/koyo", KOYO, &[&arrived])]);
    answered(&mut held, mac, &[("/Users/me/koyo", KOYO, &[&left])]);
    assert_eq!(
        list(&mut one, &held)[0].worktrees,
        [on(buildbox, &arrived)],
        "the copy that moved fewer times was shown, though it was listed last"
    );
    assert!(held.told_worktrees(mac, "/Users/me/koyo".into(), Vec::new()));
    assert_eq!(list(&mut one, &held)[0].worktrees, [on(buildbox, &arrived)]);
}

#[test]
fn a_worktree_under_way_stays_where_it_was_until_the_host_it_went_to_lists_it() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let mut one = OneList::default();
    let mut leaving = worktree("w-fix", "/Users/me/.koyo/worktrees/koyo/fix", "fix", 0);
    leaving.moving = Some(workspace::Moving {
        to: buildbox,
        state: workspace::MoveState::Moving { environment: false },
    });
    answered(&mut held, buildbox, &[("/home/me/koyo", KOYO, &[])]);
    answered(&mut held, mac, &[("/Users/me/koyo", KOYO, &[&leaving])]);
    assert_eq!(list(&mut one, &held)[0].worktrees, [on(mac, &leaving)]);
    assert!(held.told_worktrees(mac, "/Users/me/koyo".into(), Vec::new()));
    assert_eq!(
        list(&mut one, &held)[0].worktrees,
        [on(mac, &leaving)],
        "parked as the move ends, before buildbox lists it"
    );
    let arrived = worktree("w-fix", "/home/me/.koyo/worktrees/koyo/fix", "fix", 1);
    assert!(held.told_worktrees(buildbox, "/home/me/koyo".into(), vec![arrived.clone()]));
    assert_eq!(list(&mut one, &held)[0].worktrees, [on(buildbox, &arrived)]);
}

#[test]
fn an_answer_older_than_what_the_host_said_since_is_not_taken_in() {
    let (mac, _) = hosts();
    let mut held = Held::default();
    let mut one = OneList::default();
    let main = worktree("w-main", "/Users/me/koyo", "main", 0);
    let side = worktree("w-side", "/Users/me/koyo-side", "side", 0);
    answered(&mut held, mac, &[("/Users/me/koyo", KOYO, &[])]);
    let asked = held.follow(mac);
    let both = vec![main.clone(), side.clone()];
    assert!(held.told_worktrees(mac, "/Users/me/koyo".into(), both));
    assert!(!held.listed(mac, "/Users/me/koyo".into(), vec![main.clone()], asked));
    assert_eq!(list(&mut one, &held)[0].worktrees, [on(mac, &main), on(mac, &side)]);
}

#[test]
fn a_worktrees_project_is_held_by_every_host_that_lists_it() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let mut one = OneList::default();
    let here = worktree("w-main", "/Users/me/koyo", "main", 0);
    let there = worktree("w-fix", "/home/me/.koyo/worktrees/koyo/fix", "fix", 1);
    answered(&mut held, buildbox,
        &[("/home/me/.koyo/repos/koyo.git", KOYO, &[&there])],
    );
    answered(&mut held, mac, &[("/Users/me/koyo", KOYO, &[&here])]);
    list(&mut one, &held);
    assert_eq!(
        one.holders().get(&koyo()),
        Some(&vec![mac, buildbox]), "in the order of their keys");
}

#[test]
fn what_a_host_lists_now_is_newer_than_what_a_run_before_kept() {
    let (mac, buildbox) = hosts();
    let fix = worktree("w-fix", "/Users/me/koyo-fix", "fix", 0);
    let moved = worktree("w-fix", "/home/me/koyo-fix", "fix", 0);
    let mut before = Held::default();
    let mut kept = OneList::default();
    for _ in 0..3 {
        answered(&mut before, mac, &[("/Users/me/koyo", KOYO, &[&fix])]);
    }
    list(&mut kept, &before);
    let listed = vec![(mac, kept.listed(&mac).unwrap().clone())];
    let mut taken = OneList::of_kept(listed, kept.shown().to_vec());
    let mut live = Held::default();
    live.number_from(taken.newest());
    answered(&mut live, buildbox, &[("/home/me/koyo", KOYO, &[&moved])]);
    assert!(taken.take(buildbox, live.listing(&buildbox).unwrap()));
    assert_eq!(taken.list()[0].worktrees, [on(buildbox, &moved)], "the listing kept won");
}

#[test]
fn a_hosts_listing_taken_whole_replaces_the_one_before_and_takes_its_projects_gone_along() {
    let (mac, buildbox) = hosts();
    let main = worktree("w-main", "/Users/me/koyo", "main", 0);
    let fix = worktree("w-fix", "/home/me/koyo-fix", "fix", 0);
    let mut live = Held::default();
    answered(&mut live, mac, &[("/Users/me/koyo", KOYO, &[&main])]);
    answered(&mut live, buildbox, &[("/home/me/koyo", KOYO, &[&fix])]);
    let mut taken = OneList::default();
    assert!(taken.take(mac, live.listing(&mac).unwrap()));
    assert!(taken.take(buildbox, live.listing(&buildbox).unwrap()));
    assert!(!taken.take(mac, live.listing(&mac).unwrap()), "the same listing again");
    assert_eq!(taken.list()[0].worktrees, [on(mac, &main), on(buildbox, &fix)]);

    answered(&mut live, buildbox, &[]);
    assert!(taken.take(buildbox, live.listing(&buildbox).unwrap()));
    assert_eq!(taken.list()[0].worktrees, [on(mac, &main)], "its project gone with its worktree");
    taken.forget(mac);
    assert_eq!(taken.list(), [], "a host forgotten");
}
