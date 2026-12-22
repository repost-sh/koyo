use std::collections::HashMap;

use koyo_app_api::ops::shared::PaneKind;
use koyo_app_api::ops::tab::{TabListOutput, WorktreeTabs};
use koyo_workspace_api::WorktreeId;

use super::{MoveTo, tabs};
use crate::fixtures::{group, hosts, pane, tab};
use crate::follows::Handed;

#[test]
fn a_macs_listing_is_each_worktrees_tabs_by_its_id() {
    let (mac, _) = hosts();
    let listed = TabListOutput {
        worktrees: [("/w/koyo", "km"), ("/w/site", "sm")]
            .map(|(path, id)| WorktreeTabs {
                path: path.to_owned(),
                tabs: Vec::new(),
                worktree: id.to_owned(),
            })
            .to_vec(),
        persons: None,
    };
    let by_id = HashMap::from([
        (WorktreeId("km".to_owned()), Vec::new()),
        (WorktreeId("sm".to_owned()), Vec::new()),
    ]);
    assert!(tabs(mac, listed) == Handed::Tabs { mac, listed: by_id });
}

#[test]
fn a_tabs_pages_are_its_panes_with_a_groups_terminals_each_one_and_the_move_each_offers() {
    let listed = || {
        vec![
            pane(1, PaneKind::Chat, Some("cli"), Some("c1")),
            group(2, "Terminals", &["t1", "t2"]),
            pane(3, PaneKind::Terminal, Some("t3"), None),
        ]
    };
    let laid = tab(listed(), 3);
    let pages: Vec<_> = (laid.pages.iter())
        .map(|page| (page.pane, page.terminal.as_deref(), page.group.as_deref(), page.moves))
        .collect();
    let (titled, out) = (Some("Terminals"), Some(MoveTo::NewTab));
    assert_eq!(
        pages,
        [
            (1, Some("cli"), None, None),
            (2, Some("t1"), titled, out),
            (2, Some("t2"), titled, out),
            (3, Some("t3"), None, Some(MoveTo::Group)),
        ],
        "a chat in its provider's own CLI offers no move"
    );
    assert_eq!(laid.current, Some(3));
    assert_eq!(tab(listed(), 2).current, Some(1), "the terminal the group shows");
    assert_eq!(tab(listed(), 9).current, None, "a pane the tab hasn't");
}
