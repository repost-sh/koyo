//! The window and the pinned pages a released build kept, carried over to keys and ids as the
//! first launch with this one reads them, and written again so the next launch reads them as they
//! are: this machine's projects and worktrees named as its service names them, the rest gone,
//! another host's too.

use std::path::Path;

use serde_json::json;

use super::super::pinned::{self, KeptPins};
use super::super::torn::{Fills, KeptHolds};
use super::super::{Kept, KeptFrame, KeptHeld, KeptPane, KeptTorn, KeptTree};
use super::read;
use crate::blocking::in_test;
use crate::place::HostId;
use crate::place::before::stand_in::{
    APP, Asked, FEAT, GONE, elsewhere, id, key, read_json, write_json,
};
use crate::test_support::scratch;

fn page(url: &str) -> KeptTree {
    KeptTree::Pane(KeptPane::Page {
        url: url.into(),
        title: String::new(),
        by_agent: false,
        session: koyo_browser_ipc::Session::default(),
    })
}

fn read_window(path: &Path, asked: &Asked) -> Kept {
    in_test(|may| read(path, &asked.naming(), may)).expect("the window")
}

fn read_pins(path: &Path, asked: &Asked) -> KeptPins {
    in_test(|may| pinned::read_file(path, &asked.naming(), may))
}

#[test]
fn a_released_builds_window_is_carried_to_keys_and_ids_once() {
    let path = scratch("carry-window").join("window.json");
    let tabs = |urls: &[&str]| urls.iter().map(|url| page(url)).collect::<Vec<_>>();
    write_json(&path, &json!({
        "projects": [{ "project": APP, "checkout": FEAT }],
        "checkouts": [
            { "project": APP, "checkout": FEAT, "shown": 1, "collapsed": true,
              "tabs": tabs(&["https://a.test/", "https://b.test/"]) },
            { "project": GONE, "checkout": GONE, "tabs": tabs(&["https://gone.test/"]) },
            { "host": "4f2a", "project": APP, "checkout": APP, "tabs": tabs(&["https://x.test/"]) },
        ],
        "spaces": [{ "space": 1, "tabs": [
            { "url": "https://loose.test/", "project": APP },
            { "url": "https://none.test/", "project": GONE },
        ] }],
    }));
    let asked = Asked::default();
    let window = read_window(&path, &asked);
    let [project] = &window.projects[..] else { panic!("{window:?}") };
    assert_eq!((&project.key, project.name.as_str()), (&key(), "app"));
    let hosts: Vec<_> = (project.hosts.iter()).map(|held| (held.host, held.path.as_path())).collect();
    assert_eq!(hosts, [(HostId::This, Path::new(APP))]);
    assert_eq!(project.selected, Some(id("feat")));
    let worktrees: Vec<_> = (project.worktrees.iter())
        .map(|worktree| (&worktree.id, worktree.seat.path.to_str().unwrap(), worktree.main))
        .collect();
    assert_eq!(worktrees, [(&id("main"), APP, true), (&id("feat"), FEAT, false)]);
    let feat = &project.worktrees[1];
    assert_eq!((feat.shown, feat.collapsed), (1, true));
    assert_eq!(feat.tabs, [page("https://a.test/"), page("https://b.test/")]);
    assert!(project.worktrees[0].tabs.is_empty(), "another host's tabs go");
    let loose: Vec<_> = window.spaces[0].tabs.iter().map(|tab| tab.project.clone()).collect();
    assert_eq!(loose, [Some(key()), None]);
    assert_eq!(asked.asked(), ["projects", APP], "the worktrees of the project named alone");
    assert_eq!(read_json(&path)["projects"][0]["key"], json!(key()));

    let written = std::fs::read(&path).unwrap();
    let again = Asked::default();
    assert_eq!(read_window(&path, &again), window);
    assert!(again.asked().is_empty(), "carried already, nothing's asked");
    assert_eq!(std::fs::read(&path).unwrap(), written, "nor written again");
}

/// The windows torn off a v0.1.24 build kept, by their projects' main checkouts and the
/// checkouts they had selected, are kept by the project's key and the worktree's id, and each
/// checkout's tabs they held stay on its worktree; one whose project this machine's service
/// doesn't list goes.
#[test]
fn the_windows_torn_off_a_released_build_kept_are_carried_to_keys_and_ids() {
    let path = scratch("carry-torn").join("window.json");
    let frame = json!({ "fills": "windowed", "x": 120.0, "y": 80.0, "width": 900.0,
                        "height": 600.0 });
    write_json(&path, &json!({
        "projects": [{ "project": APP, "checkout": FEAT }],
        "checkouts": [
            { "project": APP, "checkout": FEAT, "shown": 0,
              "tabs": [page("https://a.test/"), page("https://b.test/")],
              "held": [{ "window": 4, "tabs": [1], "shown": 1 }] },
        ],
        "torn": [
            { "number": 4, "project": APP, "holds": "checkout", "checkout": FEAT, "frame": frame },
            { "number": 5, "project": GONE, "checkout": GONE, "frame": frame },
        ],
    }));
    let window = read_window(&path, &Asked::default());
    let frame = KeptFrame {
        fills: Fills::Windowed,
        x: 120.,
        y: 80.,
        width: 900.,
        height: 600.,
        screen: None,
    };
    let torn = KeptTorn {
        number: 4,
        from: None,
        project: key(),
        holds: KeptHolds::Checkout,
        checkout: Some(id("feat")),
        frame,
    };
    assert_eq!(window.torn, [torn], "the one of a project the service doesn't list goes");
    let feat = &window.projects[0].worktrees[1];
    assert_eq!(feat.id, id("feat"));
    let held = KeptHeld {
        window: 4,
        tabs: vec![1],
        shown: 1,
    };
    assert_eq!(feat.held, [held], "the tab it held, still its");
    let written = read_json(&path);
    assert_eq!(written["torn"][0]["project"], json!(key()));
    assert_eq!(written["torn"][0]["checkout"], json!(id("feat")));

    let again = Asked::default();
    assert_eq!(read_window(&path, &again), window);
    assert!(again.asked().is_empty(), "carried already, nothing's asked");
}

/// With no window file, the pages the builds before those kept in their own file come back in
/// it, each a tab of its own on its worktree, and that file is left for a build that reads it.
#[test]
fn the_pages_of_the_builds_before_the_window_file_come_back_in_it() {
    let path = scratch("carry-browser-tabs").join("window.json");
    let pages = json!({ "checkouts": [{
        "project": APP, "checkout": FEAT,
        "tabs": [
            { "url": "https://example.com/", "title": "Example" },
            { "url": "http://localhost:3000/" },
        ],
    }] });
    write_json(&path.with_file_name("browser-tabs.json"), &pages);
    let window = read_window(&path, &Asked::default());
    let tabs: Vec<_> = (window.projects.iter())
        .flat_map(|project| &project.worktrees)
        .map(|worktree| (worktree.id.clone(), worktree.tabs.len()))
        .collect();
    assert_eq!(tabs, [(id("main"), 0), (id("feat"), 2)]);
    assert_eq!(read_json(&path.with_file_name("browser-tabs.json")), pages, "left as it was");
    let again = Asked::default();
    assert_eq!(read_window(&path, &again), window, "the window's file read from then on");
    assert!(again.asked().is_empty());
}

/// A pinned page's project named by its main checkout is named by its key; one another host
/// held, as development builds wrote it, goes, as one this machine doesn't list does.
#[test]
fn a_pinned_pages_project_is_carried_to_its_key_and_another_hosts_goes() {
    let path = scratch("carry-pinned").join("pinned-tabs.json");
    let pin = |url: &str, project| json!({ "url": url, "pinnedUrl": url, "project": project });
    write_json(&path, &json!({ "version": 1, "tabs": [
        pin("https://here.test/", json!(APP)),
        pin("https://there.test/", elsewhere(APP)),
        pin("https://gone.test/", json!(GONE)),
    ] }));
    let asked = Asked::default();
    let pins = read_pins(&path, &asked);
    let projects: Vec<_> = pins.tabs.iter().map(|tab| tab.project.clone()).collect();
    assert_eq!(projects, [Some(key()), None, None]);
    let written = read_json(&path);
    assert_eq!(written["tabs"][0]["project"], json!(key()));
    let there = &written["tabs"][1];
    assert!(there.get("project").is_none(), "another host's project goes: {there}");
    assert_eq!(asked.asked(), ["projects"]);

    let written = std::fs::read(&path).unwrap();
    let again = Asked::default();
    assert_eq!(read_pins(&path, &again), pins);
    assert!(again.asked().is_empty(), "carried already, nothing's asked");
    assert_eq!(std::fs::read(&path).unwrap(), written, "nor written again");
}
