//! The windows torn off the main window, kept with it (`torn.rs`): each opens again where it was
//! as the window comes back from the file, holding the tabs it held, under a number of its own,
//! and is kept as it is from then on.

use gpui_kit::TestAppContext;

use super::{file, launched, main_with, page, written};
use crate::model::Win;
use crate::place::Seat;
use crate::shell::kept::torn::{Fills, KeptHolds};
use crate::shell::kept::{KeptFrame, KeptHeld, KeptTorn};
use crate::test_support::repo;

#[gpui_kit::test]
fn a_window_torn_off_opens_again_where_it_was_holding_what_it_held(cx: &mut TestAppContext) {
    let root = repo("kept-torn", &[("README.md", "hi\n")]);
    let frame = KeptFrame {
        fills: Fills::Windowed,
        x: 120.,
        y: 80.,
        width: 900.,
        height: 600.,
        screen: None,
    };
    let tabs = [
        page("https://example.com/", "Example"),
        page("https://example.org/", "Org"),
    ];
    let mut kept = main_with(&root, 0, &tabs);
    kept.projects[0].worktrees[0].held = vec![KeptHeld {
        window: 7,
        tabs: vec![1],
        shown: 1,
    }];
    kept.torn = vec![KeptTorn {
        number: 7,
        from: None,
        project: Seat::here(&root).stand_in_key(),
        holds: KeptHolds::Tabs,
        checkout: Some(Seat::here(&root).stand_in_id()),
        frame,
    }];
    let path = file("kept-torn-file", &kept);
    let (_, shell) = launched(&path, &[&root], cx);

    let (numbers, holders, open) = cx.read(|cx| {
        let shared = shell.read(cx).shared.read(cx);
        let workspace = &shared.workspace;
        let numbers: Vec<u64> = workspace
            .torn_windows()
            .iter()
            .map(|torn| torn.number)
            .collect();
        let holders = workspace.projects[0].branches[0].holders().to_vec();
        (numbers, holders, shared.window(Win::Torn(1)).is_some())
    });
    assert_eq!(numbers, [1], "under a number of its own");
    assert_eq!(
        holders,
        [Win::Main, Win::Torn(1)],
        "holding the tab it held"
    );
    assert!(open, "its window is open");

    let now = written(&path, cx);
    assert_eq!(
        now.projects[0].worktrees[0].held,
        [KeptHeld {
            window: 1,
            tabs: vec![1],
            shown: 1,
        }]
    );
    let mut torn = now.torn;
    for torn in &mut torn {
        torn.frame.screen = None;
    }
    let was = KeptTorn {
        number: 1,
        ..kept.torn[0].clone()
    };
    assert_eq!(
        torn,
        [was],
        "kept as it is, where it is, on the screen it's on"
    );
}

#[gpui_kit::test]
fn a_window_torn_off_with_a_worktree_opens_again_holding_it(cx: &mut TestAppContext) {
    let root = repo("kept-torn-worktree", &[("README.md", "hi\n")]);
    let frame = KeptFrame {
        fills: Fills::Windowed,
        x: 120.,
        y: 80.,
        width: 900.,
        height: 600.,
        screen: None,
    };
    let mut kept = main_with(&root, 0, &[page("https://example.com/", "Example")]);
    kept.projects[0].worktrees[0].held = vec![KeptHeld {
        window: 3,
        tabs: vec![0],
        shown: 0,
    }];
    kept.torn = vec![KeptTorn {
        number: 3,
        from: None,
        project: Seat::here(&root).stand_in_key(),
        holds: KeptHolds::Checkout,
        checkout: Some(Seat::here(&root).stand_in_id()),
        frame,
    }];
    let path = file("kept-torn-worktree-file", &kept);
    let (_, shell) = launched(&path, &[&root], cx);

    let (holder, tabs) = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let unit = &workspace.projects[0].branches[0];
        (workspace.unit_holder(0, 0), unit.holders().to_vec())
    });
    assert_eq!(holder, Win::Torn(1), "it holds the worktree whole");
    assert_eq!(tabs, [Win::Torn(1)], "and the tab on it");
    let now = written(&path, cx);
    assert_eq!(
        now.torn.iter().map(|torn| torn.holds).collect::<Vec<_>>(),
        [KeptHolds::Checkout],
        "kept as it is"
    );
}

#[gpui_kit::test]
fn a_window_kept_on_a_screen_gone_opens_inside_the_main_one(cx: &mut TestAppContext) {
    let frame = KeptFrame {
        fills: Fills::Windowed,
        x: 4000.,
        y: 3000.,
        width: 900.,
        height: 600.,
        screen: Some("a screen unplugged".into()),
    };
    let (placed, display) = cx.update(|cx| frame.placed(cx));
    let fills = cx.update(|cx| {
        let main = cx.primary_display().expect("a screen");
        let (whole, fills) = (main.bounds(), main.visible_bounds());
        gpui_kit::Bounds::new(fills.origin - whole.origin, fills.size)
    });
    let gpui_kit::WindowBounds::Windowed(at) = placed else {
        panic!("windowed as it was");
    };
    assert_eq!(display, None, "on the main screen");
    assert!(fills.intersect(&at) == at, "{at:?} inside {fills:?}");
}

#[gpui_kit::test]
fn a_window_torn_off_a_torn_window_opens_again_torn_off_it(cx: &mut TestAppContext) {
    let root = repo("kept-torn-nested", &[("README.md", "hi\n")]);
    let frame = KeptFrame {
        fills: Fills::Windowed,
        x: 120.,
        y: 80.,
        width: 900.,
        height: 600.,
        screen: None,
    };
    let tabs = [
        page("https://example.com/", "Example"),
        page("https://example.org/", "Org"),
        page("https://example.net/", "Net"),
    ];
    let mut kept = main_with(&root, 0, &tabs);
    kept.projects[0].worktrees[0].held = vec![
        KeptHeld {
            window: 7,
            tabs: vec![1],
            shown: 1,
        },
        KeptHeld {
            window: 8,
            tabs: vec![2],
            shown: 2,
        },
    ];
    let window = |number: u64, from: Option<u64>| KeptTorn {
        number,
        from,
        project: Seat::here(&root).stand_in_key(),
        holds: KeptHolds::Tabs,
        checkout: Some(Seat::here(&root).stand_in_id()),
        frame: frame.clone(),
    };
    kept.torn = vec![window(7, None), window(8, Some(7))];
    let path = file("kept-torn-nested-file", &kept);
    let (_, shell) = launched(&path, &[&root], cx);

    let from = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        workspace.torn_window(2).map(|torn| torn.from)
    });
    assert_eq!(from, Some(Win::Torn(1)), "torn off the first, as it was");
    let now = written(&path, cx);
    let froms: Vec<_> = now
        .torn
        .iter()
        .map(|torn| (torn.number, torn.from))
        .collect();
    assert_eq!(froms, [(1, None), (2, Some(1))], "kept as it is");
}
