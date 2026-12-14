use std::path::PathBuf;

use koyo_gateway_wire::DeviceId;
use koyo_workspace_api::{self as workspace, Head, Key, WorktreeId};

use super::{Held, Project, Worktree};

/// The repository every host here clones, by its remote.
fn koyo() -> Key {
    Key::Remote {
        remote: "github.com/koyo/koyo".to_owned(),
    }
}

/// The worktree `id` at `path`, on `branch`, after `moves` moves.
fn worktree(id: &str, path: &str, branch: &str, moves: u32) -> workspace::Worktree {
    workspace::Worktree {
        id: WorktreeId(id.to_owned()),
        path: PathBuf::from(path),
        head: Head::Branch(branch.to_owned()),
        main: branch == "main",
        moves,
        moving: None,
        container: None,
    }
}

/// `host`'s copy of `worktree`, as the list shows it.
fn on(host: DeviceId, worktree: &workspace::Worktree) -> Worktree {
    Worktree::of(host, worktree.clone(), "koyo")
}

/// Two hosts, the first by its key.
fn hosts() -> (DeviceId, DeviceId) {
    (DeviceId::from_bytes([1; 32]), DeviceId::from_bytes([2; 32]))
}

/// `host` followed, as its calls answer: the project at `folder`, with `worktrees`.
fn answered(held: &mut Held, host: DeviceId, folder: &str, worktrees: &[&workspace::Worktree]) {
    let asked = held.follow(host);
    let project = workspace::Project {
        path: PathBuf::from(folder),
        key: koyo(),
        name: "koyo".to_owned(),
    };
    held.answered(host, vec![project], asked);
    let worktrees = worktrees
        .iter()
        .map(|worktree| (*worktree).clone())
        .collect();
    held.listed(host, folder.into(), worktrees, asked);
}

#[test]
fn two_hosts_listing_one_key_give_one_project_with_both_worktrees_each_with_its_host() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let here = worktree("w-main", "/Users/me/koyo", "main", 0);
    let there = worktree("w-fix", "/home/me/.koyo/worktrees/koyo/fix", "fix", 1);
    answered(
        &mut held,
        buildbox,
        "/home/me/.koyo/repos/koyo.git",
        &[&there],
    );
    answered(&mut held, mac, "/Users/me/koyo", &[&here]);
    assert_eq!(
        held.list(),
        [Project {
            key: koyo(),
            name: "koyo".to_owned(),
            worktrees: vec![on(mac, &here), on(buildbox, &there)],
        }]
    );
}

#[test]
fn a_host_that_cant_be_reached_keeps_its_rows_as_last_listed_and_one_removed_takes_them() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let main = worktree("w-main", "/Users/me/koyo", "main", 0);
    let fix = worktree("w-fix", "/home/me/koyo-fix", "fix", 0);
    answered(&mut held, mac, "/Users/me/koyo", &[&main]);
    answered(&mut held, buildbox, "/home/me/koyo", &[&fix]);
    let side = worktree("w-side", "/Users/me/koyo-side", "side", 0);
    let both = vec![main.clone(), side.clone()];
    assert!(held.told_worktrees(mac, "/Users/me/koyo".into(), both));
    assert_eq!(
        held.list()[0].worktrees,
        [on(mac, &main), on(mac, &side), on(buildbox, &fix)],
        "the host not heard from since lost its rows"
    );
    assert!(held.forget(&buildbox));
    assert_eq!(held.list()[0].worktrees, [on(mac, &main), on(mac, &side)]);
}

#[test]
fn a_worktree_that_moved_shows_once_on_its_new_host() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let left = worktree("w-fix", "/Users/me/.koyo/worktrees/koyo/fix", "fix", 0);
    let arrived = worktree("w-fix", "/home/me/.koyo/worktrees/koyo/fix", "fix", 1);
    answered(&mut held, buildbox, "/home/me/koyo", &[&arrived]);
    answered(&mut held, mac, "/Users/me/koyo", &[&left]);
    assert_eq!(
        held.list()[0].worktrees,
        [on(buildbox, &arrived)],
        "the copy that moved fewer times was shown, though it was listed last"
    );
    assert!(held.told_worktrees(mac, "/Users/me/koyo".into(), Vec::new()));
    assert_eq!(held.list()[0].worktrees, [on(buildbox, &arrived)]);
}

#[test]
fn a_worktree_under_way_stays_where_it_was_until_the_host_it_went_to_lists_it() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let mut leaving = worktree("w-fix", "/Users/me/.koyo/worktrees/koyo/fix", "fix", 0);
    leaving.moving = Some(workspace::Moving {
        to: buildbox,
        state: workspace::MoveState::Moving { environment: false },
    });
    answered(&mut held, buildbox, "/home/me/koyo", &[]);
    answered(&mut held, mac, "/Users/me/koyo", &[&leaving]);
    assert_eq!(held.list()[0].worktrees, [on(mac, &leaving)]);
    assert!(held.told_worktrees(mac, "/Users/me/koyo".into(), Vec::new()));
    assert_eq!(
        held.list()[0].worktrees,
        [on(mac, &leaving)],
        "parked as the move ends, before buildbox lists it"
    );
    let arrived = worktree("w-fix", "/home/me/.koyo/worktrees/koyo/fix", "fix", 1);
    assert!(held.told_worktrees(buildbox, "/home/me/koyo".into(), vec![arrived.clone()]));
    assert_eq!(held.list()[0].worktrees, [on(buildbox, &arrived)]);
}

#[test]
fn an_answer_older_than_what_the_host_said_since_is_not_taken_in() {
    let (mac, _) = hosts();
    let mut held = Held::default();
    let main = worktree("w-main", "/Users/me/koyo", "main", 0);
    let side = worktree("w-side", "/Users/me/koyo-side", "side", 0);
    answered(&mut held, mac, "/Users/me/koyo", &[]);
    let asked = held.follow(mac);
    let both = vec![main.clone(), side.clone()];
    assert!(held.told_worktrees(mac, "/Users/me/koyo".into(), both));
    assert!(!held.listed(mac, "/Users/me/koyo".into(), vec![main.clone()], asked));
    assert_eq!(held.list()[0].worktrees, [on(mac, &main), on(mac, &side)]);
}

#[test]
fn a_worktrees_project_is_held_by_every_host_that_lists_it_and_by_none_for_one_unlisted() {
    let (mac, buildbox) = hosts();
    let mut held = Held::default();
    let here = worktree("w-main", "/Users/me/koyo", "main", 0);
    let there = worktree("w-fix", "/home/me/.koyo/worktrees/koyo/fix", "fix", 1);
    answered(&mut held, buildbox, "/home/me/.koyo/repos/koyo.git", &[&there]);
    answered(&mut held, mac, "/Users/me/koyo", &[&here]);
    held.list();
    assert_eq!(held.holders(&there.id), [mac, buildbox], "in the order of their keys");
    assert!(held.holders(&WorktreeId("w-gone".to_owned())).is_empty());
}
