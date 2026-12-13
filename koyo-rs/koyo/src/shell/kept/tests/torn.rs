//! The windows torn off the main window, kept with it (`torn.rs`): each opens again where it was
//! once git lists its project, holding the tabs it held, under a number of its own, and is kept
//! as it is from then on.

use gpui_kit::TestAppContext;

use super::{file, launch, main_with, page, written};
use crate::model::Win;
use crate::shell::kept::torn::Fills;
use crate::shell::kept::{KeptFrame, KeptHeld, KeptTorn};
use crate::test_support::{repo, shell_with};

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
    kept.checkouts[0].held = vec![KeptHeld {
        window: 7,
        tabs: vec![1],
        shown: 1,
    }];
    kept.torn = vec![KeptTorn {
        number: 7,
        project: root.clone(),
        whole: false,
        checkout: Some(root.clone()),
        frame,
    }];
    let path = file("kept-torn-file", &kept);
    let (_, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);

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
        now.checkouts[0].held,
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
