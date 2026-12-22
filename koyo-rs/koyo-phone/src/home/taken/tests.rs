use std::collections::HashMap;

use koyo_app_api::ops::shared::PaneKind;
use koyo_pool_api::DeviceId;
use koyo_workspace_api::{Key, WorktreeId};

use super::Taken;
use crate::fixtures::{answered, build, listed_terminal, pane, shared, tab, worktree};
use crate::home::kept::{Cache, Cached};
use crate::home::{HomeRow, pass};
use crate::layouts::{self, LaidTab, Listed};
use crate::projects::Held;
use crate::spaces::{Placed, Sidebar, Space};
use crate::update::Update;

/// The Mac's tab of the terminal `handle` alone, in the pane `at`.
fn alone(at: u64, handle: &str) -> LaidTab {
    tab(vec![pane(at, PaneKind::Terminal, Some(handle), None)], at)
}

/// The Mac's tabs of its worktree `km`.
fn tabs(listed: Vec<LaidTab>) -> Listed {
    HashMap::from([(WorktreeId("km".to_owned()), listed)])
}

/// The Mac's sidebar: its project `koyo` in the space `Work`, which it shows.
fn sidebar() -> Sidebar {
    Sidebar {
        spaces: vec![Space {
            id: 1,
            name: "Work".to_owned(),
            projects: vec![Placed {
                key: Key::Remote {
                    remote: "koyo".to_owned(),
                },
                worktrees: vec![WorktreeId("km".to_owned())],
            }],
        }],
        shown: 1,
    }
}

/// What the phone's folder keeps of the Mac `mac`: its project `koyo` with its worktree `km`,
/// the Mac's tab of the terminal `t1` in it, and its sidebar.
fn kept(mac: DeviceId) -> Cache {
    let mut held = Held::default();
    let km = worktree("km", "/w/koyo", "main", 0);
    answered(&mut held, mac, &[("/w/koyo", "koyo", &[&km])]);
    let cached = Cached {
        key: mac,
        projects: held.listing(&mac).cloned(),
        threads: Some(Vec::new()),
        terminals: Some(vec![listed_terminal("t1", "/w/koyo")]),
        tabs: Some(tabs(vec![alone(4, "t1")])),
        sidebar: Some(sidebar()),
    };
    Cache::new(build(), vec![cached], Vec::new())
}

#[test]
fn a_home_kept_in_the_folder_is_handed_on_at_once_while_its_mac_is_being_called() {
    let (phone, _, _going) = shared("kept-at-once");
    assert!(pass(&phone, &phone.state()).is_none(), "nothing kept, nothing heard of the Mac");

    let (phone, mac, _going) = shared("kept-at-once");
    *phone.home.taken.lock() = Taken::of_cache(kept(mac));
    let pass = pass(&phone, &phone.state()).expect("the kept home held back");
    let home = pass.home.expect("no home of what was kept");
    assert_eq!(home.spaces.len(), 1);
    assert_eq!(home.spaces[0].name.as_deref(), Some("Work"), "the Mac's space");
    let rows = &home.spaces[0].projects[0].worktrees[0].rows;
    assert!(
        matches!(
            rows.as_slice(),
            [HomeRow::Session {
                to_group: Some(_),
                ..
            }]
        ),
        "the terminal not in its tab of its own: {rows:?}"
    );
    let laid = |update: &Update| {
        matches!(
            update,
            Update::Layout {
                layout: Some(_),
                ..
            }
        )
    };
    assert!(pass.layouts.iter().any(laid), "the session's screen has no layout of it");
}

#[test]
fn what_the_mac_answers_again_replaces_what_was_kept_and_what_it_doesnt_stays() {
    let (phone, mac, _going) = shared("kept-replaced");
    let mut taken = Taken::of_cache(kept(mac));
    taken.take(&phone, mac);
    assert_eq!(taken.tabs.get(&mac), Some(&tabs(vec![alone(4, "t1")])), "the app said nothing");
    assert_eq!(taken.sidebars.get(&mac), Some(&sidebar()));
    assert!(taken.projects.listed(&mac).is_some(), "the projects it never answered again");

    let split = vec![alone(4, "t1"), alone(5, "t2")];
    layouts::took(&phone, mac, tabs(split.clone()), (None, 1));
    taken.take(&phone, mac);
    assert_eq!(taken.tabs.get(&mac), Some(&tabs(split)), "the app's answer");
    assert_eq!(taken.sidebars.get(&mac), Some(&sidebar()), "the spaces it never answered again");
    assert!(taken.changed.home && taken.changed.tabs.contains_key(&mac));
}

#[test]
fn a_pane_the_person_at_the_mac_moves_to_changes_its_layout_and_not_the_home() {
    let (phone, mac, _going) = shared("kept-moved");
    *phone.home.taken.lock() = Taken::of_cache(kept(mac));
    let state = phone.state();
    assert!(pass(&phone, &state).is_some_and(|pass| pass.home.is_some()));
    let panes = || [4, 6].map(|at| pane(at, PaneKind::Terminal, Some("t1"), None)).to_vec();
    let (two, moved) = (tab(panes(), 4), tab(panes(), 6));
    let mut taken = phone.home.taken.lock();
    layouts::took(&phone, mac, tabs(vec![two]), (None, 1));
    taken.take(&phone, mac);
    assert!(taken.changed.home, "a split the home draws");
    taken.changed = super::Changed::default();
    layouts::took(&phone, mac, tabs(vec![moved]), (None, 1));
    taken.take(&phone, mac);
    assert!(taken.changed.tabs.contains_key(&mac) && !taken.changed.home, "the pane the Mac is in");
}
