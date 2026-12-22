use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use koyo_app_api::ops::shared::PaneKind;
use koyo_chat_api::activity::{Activity, Attention};
use koyo_pool_api::DeviceId;
use koyo_workspace_api::{Key, WorktreeId};

use super::rows::shape;
use super::tree::{Parts, home};
use super::{Home, HomeRow, HomeSession, ToGroup};
use crate::answered::Answered;
use crate::fixtures::{group, hosts, listed_terminal, pane, tab, thread, worktree};
use crate::layouts::Listed;
use crate::projects::{Project, Worktree};
use crate::spaces::{Placed, Sidebar, Space};
use crate::update::{ListedTerminal, ListedThread};

/// What the home is made of in these tests: a Mac and a server, and what each lists.
struct Made {
    hosts: Vec<DeviceId>,
    projects: Vec<Project>,
    holders: HashMap<Key, Vec<DeviceId>>,
    macs: HashSet<DeviceId>,
    laid: HashMap<DeviceId, Listed>,
    sidebar: Option<Sidebar>,
    threads: Answered<Vec<Arc<ListedThread>>>,
    terminals: Answered<Vec<Arc<ListedTerminal>>>,
}

impl Made {
    fn home(&self) -> Home {
        let drawn = |listed: &Listed| {
            (listed.iter())
                .map(|(id, tabs)| (id.clone(), tabs.iter().map(shape).collect()))
                .collect()
        };
        let shapes = (self.laid.iter())
            .map(|(mac, listed)| (*mac, drawn(listed)))
            .collect();
        home(&Parts {
            hosts: &self.hosts,
            projects: &self.projects,
            holders: &self.holders,
            macs: &self.macs,
            shapes: &shapes,
            picked: None,
            sidebar: self.sidebar.as_ref(),
            threads: &self.threads,
            terminals: &self.terminals,
        })
    }
}

fn key(name: &str) -> Key {
    Key::Remote {
        remote: name.to_owned(),
    }
}

fn id(id: &str) -> WorktreeId {
    WorktreeId(id.to_owned())
}

/// The project `name`, its worktrees each on its host, by its id and its folder.
fn project(name: &str, worktrees: &[(DeviceId, &str, &str)]) -> Project {
    Project {
        key: key(name),
        name: name.to_owned(),
        worktrees: (worktrees.iter())
            .map(|(host, id, path)| Worktree::of(*host, worktree(id, path, id, 0), name))
            .collect(),
    }
}

/// The Mac `koyo-macbook` with `koyo` (`km`, `ks`) and `site` (`sm`), the server `buildbox` with
/// a worktree of `koyo` (`kb`) and of `lone` (`lb`), which no Mac holds; the Mac's app listing
/// no tabs, and nothing open.
fn made() -> Made {
    let (mac, server) = hosts();
    let koyo = project(
        "koyo",
        &[(mac, "km", "/w/koyo"), (mac, "ks", "/w/koyo-side"), (server, "kb", "/srv/koyo")],
    );
    let site = project("site", &[(mac, "sm", "/w/site")]);
    let lone = project("lone", &[(server, "lb", "/srv/lone")]);
    Made {
        hosts: vec![mac, server],
        projects: vec![koyo, site, lone],
        holders: HashMap::from([
            (key("koyo"), vec![mac, server]),
            (key("site"), vec![mac]),
            (key("lone"), vec![server]),
        ]),
        macs: HashSet::from([mac]),
        laid: HashMap::from([(mac, Listed::new())]),
        sidebar: None,
        threads: Answered::default(),
        terminals: Answered::default(),
    }
}

/// The names of each space's projects.
fn spaced(home: &Home) -> Vec<Vec<&str>> {
    (home.spaces.iter())
        .map(|space| {
            (space.projects.iter())
                .map(|project| project.name.as_str())
                .collect()
        })
        .collect()
}

/// The ids of `project`'s worktrees, as the home lists them.
fn worktrees<'a>(home: &'a Home, project: &str) -> Vec<&'a str> {
    let listed = home
        .projects()
        .find(|listed| listed.name == project)
        .unwrap();
    (listed.worktrees.iter())
        .map(|worktree| worktree.worktree.checkout.id.0.as_str())
        .collect()
}

/// The rows of the worktree `id`, each as the sessions it holds, and its move back in the group.
fn rows(home: &Home, id: &str) -> Vec<(Vec<String>, Option<ToGroup>)> {
    let worktree = home
        .worktrees()
        .find(|worktree| worktree.worktree.checkout.id.0 == id)
        .unwrap();
    (worktree.rows.iter())
        .map(|row| match row {
            HomeRow::Tab(tab) => (tab.sessions.iter().map(named).collect(), None),
            HomeRow::Session { session, to_group } => (vec![named(session)], to_group.clone()),
        })
        .collect()
}

fn named(session: &HomeSession) -> String {
    match session {
        HomeSession::Chat { thread, .. } => thread.summary.id.0.clone(),
        HomeSession::Terminal { terminal, .. } => terminal.summary.record.handle.0.clone(),
    }
}

#[test]
fn the_home_lists_the_projects_in_the_macs_spaces_and_their_worktrees_in_its_order() {
    let mut made = made();
    let placed = |name: &str, worktrees: &[&str]| Placed {
        key: key(name),
        worktrees: worktrees.iter().map(|worktree| id(worktree)).collect(),
    };
    let space = |id: u64, name: &str, projects: Vec<Placed>| Space {
        id,
        name: name.to_owned(),
        projects,
    };
    made.sidebar = Some(Sidebar {
        spaces: vec![
            space(4, "Web", vec![placed("site", &[])]),
            space(2, "Core", vec![placed("koyo", &["kb", "km"])]),
            space(7, "Empty", vec![]),
        ],
        shown: 2,
    });
    let home = made.home();
    let names: Vec<_> = (home.spaces.iter())
        .map(|space| (space.id, space.name.as_deref()))
        .collect();
    assert_eq!(names, [(Some(4), Some("Web")), (Some(2), Some("Core")), (Some(7), Some("Empty"))]);
    assert_eq!(
        home.spaces
            .iter()
            .map(|space| space.shown)
            .collect::<Vec<_>>(),
        [false, true, false]
    );
    assert_eq!(spaced(&home), [vec!["site"], vec!["koyo", "lone"], vec![]], "no space holds lone");
    assert_eq!(worktrees(&home, "koyo"), ["kb", "km", "ks"], "the sidebar's order, the rest after");

    made.sidebar = None;
    let one = made.home();
    assert_eq!((one.spaces.len(), one.spaces[0].id, one.spaces[0].shown), (1, None, true));
    assert_eq!(spaced(&one), [vec!["koyo", "site", "lone"]], "the pool's order");
    assert_eq!(worktrees(&one, "koyo"), ["km", "ks", "kb"]);
}

#[test]
fn a_macs_tab_of_a_split_or_a_terminal_group_is_one_row_and_every_other_session_one_of_its_own() {
    let mut made = made();
    let (mac, _) = hosts();
    let tabs = vec![
        tab(vec![
            pane(1, PaneKind::Terminal, Some("t2"), None),
            pane(2, PaneKind::Chat, None, Some("c1")),
        ], 1),
        tab(vec![group(3, "Terminals", &["t3", "t4"])], 3),
        tab(vec![pane(5, PaneKind::Terminal, Some("t1"), None)], 5),
        tab(vec![pane(6, PaneKind::Browser, None, None)], 6),
    ];
    made.laid.insert(mac, HashMap::from([(id("km"), tabs)]));
    let at_work = Activity::default().with_waiting(true);
    made.threads.set(
        mac,
        vec![
            thread("c1", "/w/koyo/src", true, Activity::default()),
            thread("c2", "/w/koyo", false, at_work),
            thread("c3", "/w/koyo-sidecar", true, Activity::default()),
        ],
    );
    let terminals = ["t1", "t2", "t3", "t4", "t6"].map(|handle| listed_terminal(handle, "/w/koyo"));
    made.terminals.set(mac, terminals.to_vec());
    let home = made.home();
    let to_group = ToGroup {
        mac,
        pane: 5,
        terminal: "t1".to_owned(),
    };
    assert_eq!(
        rows(&home, "km"),
        [
            (vec!["t2".to_owned(), "c1".to_owned()], None),
            (vec!["t3".to_owned(), "t4".to_owned()], None),
            (vec!["t1".to_owned()], Some(to_group)),
            (vec!["t6".to_owned()], None),
        ],
        "the tabs' order, what no tab shows after"
    );
    let worktree = &home.spaces[0].projects[0].worktrees[0];
    assert_eq!(worktree.untold.attention, Some(Attention::NeedsYou), "the chat no tab shows");
    let HomeRow::Tab(split) = &worktree.rows[0] else {
        panic!("the split isn't a row of its own");
    };
    assert_eq!((split.place, split.tabs, split.group.as_deref()), (0, 4, None));
    assert!(split.tab.pages.iter().all(|page| page.title.is_empty()), "titles change as used");
    let HomeRow::Tab(grouped) = &worktree.rows[1] else {
        panic!("the group isn't a row of its own");
    };
    assert_eq!((grouped.place, grouped.group.as_deref()), (1, Some("Terminals")));
    let pages: Vec<_> = (grouped.tab.pages.iter())
        .map(|page| (page.pane, page.terminal.as_deref(), page.group.as_deref(), page.title.as_str()))
        .collect();
    let titled = Some("Terminals");
    assert_eq!(
        pages,
        [(3, Some("t3"), titled, ""), (3, Some("t4"), titled, "")],
        "each terminal a page, the group's title kept"
    );
}

#[test]
fn a_worktree_whose_sessions_stand_alone_has_a_row_for_each_its_chats_first() {
    let mut made = made();
    let (mac, _) = hosts();
    made.laid.remove(&mac);
    made.threads.set(mac, vec![thread("c1", "/w/koyo", true, Activity::default())]);
    made.terminals.set(
        mac,
        vec![listed_terminal("t1", "/w/koyo"), listed_terminal("t2", "/w/koyo-side")],
    );
    let home = made.home();
    let one = |name: &str| (vec![name.to_owned()], None);
    assert_eq!(rows(&home, "km"), [one("c1"), one("t1")], "the Mac's app never answered");
    assert_eq!(rows(&home, "ks"), [one("t2")]);
    assert_eq!(rows(&home, "sm"), []);
}

#[test]
fn a_servers_worktree_is_laid_out_by_the_mac_that_holds_its_project_and_alone_where_none_does() {
    let mut made = made();
    let (mac, server) = hosts();
    let laid = HashMap::from([(
        id("kb"),
        vec![tab(vec![pane(9, PaneKind::Terminal, Some("s1"), None)], 9)],
    )]);
    made.laid.insert(mac, laid);
    made.terminals.set(
        server,
        vec![listed_terminal("s1", "/srv/koyo"), listed_terminal("s2", "/srv/lone")],
    );
    let home = made.home();
    let to_group = ToGroup {
        mac,
        pane: 9,
        terminal: "s1".to_owned(),
    };
    assert_eq!(rows(&home, "kb"), [(vec!["s1".to_owned()], Some(to_group))], "the Mac lays it out");
    assert_eq!(rows(&home, "lb"), [(vec!["s2".to_owned()], None)], "no Mac holds it");
}

#[test]
fn a_worktree_on_a_host_the_pool_has_not_is_left_out_with_a_project_of_none_else() {
    let mut made = made();
    let (_, server) = hosts();
    made.hosts.retain(|host| *host != server);
    let home = made.home();
    assert_eq!(spaced(&home), [vec!["koyo", "site"]]);
    assert_eq!(worktrees(&home, "koyo"), ["km", "ks"]);
    let path = |home: &Home| home.spaces[0].projects[0].worktrees[0].worktree.checkout.path.clone();
    assert_eq!(path(&home), PathBuf::from("/w/koyo"));
}

#[test]
fn each_host_lists_its_sessions_in_no_worktree_of_the_home_apart_and_a_host_of_none_too() {
    let mut made = made();
    let (mac, server) = hosts();
    made.threads.set(
        mac,
        vec![
            thread("c1", "/w/koyo", true, Activity::default()),
            thread("c2", "/elsewhere", true, Activity::default()),
            thread("c3", "/elsewhere", false, Activity::default()),
        ],
    );
    let mut nowhere = listed_terminal("t2", "/w/koyo");
    Arc::make_mut(&mut nowhere).summary.record.worktree = None;
    made.terminals
        .set(mac, vec![listed_terminal("t1", "/w/koyo"), nowhere]);
    let home = made.home();
    let loose = |host: DeviceId| -> Vec<String> {
        let listed = home.hosts.iter().find(|listed| listed.key == host).unwrap();
        listed.loose.iter().map(named).collect()
    };
    assert_eq!(loose(mac), ["c2", "t2"], "a chat a tab shows and a terminal in no worktree");
    assert_eq!(loose(server), Vec::<String>::new(), "a host of none is listed too");
    assert_eq!(rows(&home, "km").len(), 2, "the worktree's own");
    let heard = |host: DeviceId| {
        let listed = home.hosts.iter().find(|listed| listed.key == host).unwrap();
        (listed.chats_heard, listed.terminals_heard)
    };
    assert_eq!(heard(mac), (true, true));
    assert_eq!(heard(server), (false, false), "a host never heard, whose sessions aren't known");
}

#[test]
fn a_pane_of_a_chat_in_its_providers_own_cli_ranks_its_terminal_then_its_chat() {
    let mut made = made();
    let (mac, _) = hosts();
    let tabs = vec![
        tab(vec![pane(2, PaneKind::Terminal, Some("t9"), Some("c9"))], 2),
        tab(vec![pane(1, PaneKind::Terminal, Some("t1"), None)], 1),
    ];
    made.laid.insert(mac, HashMap::from([(id("km"), tabs)]));
    made.threads.set(mac, vec![thread("c9", "/w/koyo", true, Activity::default())]);
    let terminals = ["t9", "t2", "t1"].map(|handle| listed_terminal(handle, "/w/koyo"));
    made.terminals.set(mac, terminals.to_vec());
    let home = made.home();
    let order: Vec<String> = rows(&home, "km")
        .into_iter()
        .flat_map(|(sessions, _)| sessions)
        .collect();
    assert_eq!(order, ["t9", "c9", "t1", "t2"], "the tabs' order, a pane's terminal then its chat");
}
