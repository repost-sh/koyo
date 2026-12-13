//! The window kept for the next one: the file, what it holds as tabs open, split, move and
//! close, and what waits for a checkout not listed yet. `back.rs` has the window coming back.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use koyo_gateway_control::DeviceId;

use koyo_workspace_control::Head;

use super::{Kept, KeptPane, KeptProject, KeptTree, KeptWorktree, SAVE_DELAY};
use crate::blocking::in_test;
use crate::model::{Edge, NewPane, SplitAxis};
use crate::place::before::Naming;
use crate::place::{HostId, Key, Seat};
use crate::shell::Shell;
use crate::test_support::{
    draw, init, iphone, kept_window, list_here, open_page, repo, scratch, select,
};

mod back;
mod collapsed;
mod kinds;
mod loose;
mod pinned;
mod pool;
mod quit;
mod waiting;

/// What the window's file at `path` holds, as a launch reads it.
pub(super) fn read_file(path: &Path) -> Kept {
    in_test(|may| crate::kept_file::read(path, may)).unwrap_or_default()
}

fn page(url: &str, title: &str) -> KeptTree {
    KeptTree::Pane(KeptPane::Page {
        url: url.into(),
        title: title.into(),
        by_agent: false,
        session: koyo_browser_ipc::Session::default(),
    })
}

fn split(axis: SplitAxis, ratio: f32, first: KeptTree, second: KeptTree) -> KeptTree {
    KeptTree::Split {
        axis,
        ratio,
        first: Box::new(first),
        second: Box::new(second),
    }
}

/// The worktree at `path` on this machine, on `main`, by the id a stand-in gives it, with
/// `tabs`, the one at `shown` shown; its project's main checkout when `main`.
fn worktree(path: &Path, main: bool, shown: usize, tabs: &[KeptTree]) -> KeptWorktree {
    KeptWorktree {
        id: Seat::here(path).stand_in_id(),
        seat: Seat::here(path),
        head: Head::Branch("main".into()),
        main,
        shown,
        collapsed: false,
        tabs: tabs.to_vec(),
    }
}

/// The project whose main checkout on this machine is `root`, as a stand-in names it, the
/// worktree at `selected` selected, with `worktrees`.
fn project(root: &Path, selected: &Path, worktrees: Vec<KeptWorktree>) -> KeptProject {
    let seat = Seat::here(root);
    KeptProject {
        key: seat.stand_in_key(),
        name: seat.stand_in_project_name(),
        hosts: vec![seat],
        selected: Some(Seat::here(selected).stand_in_id()),
        worktrees,
    }
}

/// The main checkout at `root`, selected in its project, with `tabs`, the one at `shown` shown.
fn main_with(root: &Path, shown: usize, tabs: &[KeptTree]) -> Kept {
    Kept {
        projects: vec![project(root, root, vec![worktree(root, true, shown, tabs)])],
        ..Kept::default()
    }
}

/// Tabs by their panes' titles, as [`tabs_of`] gives them.
fn titles(tabs: &[&[&str]]) -> Vec<Vec<String>> {
    (tabs.iter())
        .map(|tab| tab.iter().map(|title| (*title).to_owned()).collect())
        .collect()
}

/// A file for the window in a scratch folder of `name`'s, holding `kept` if there's any.
fn file(name: &str, kept: &Kept) -> PathBuf {
    let path = scratch(name).join("window.json");
    if *kept != Kept::default() {
        std::fs::write(&path, crate::kept_file::encode(kept).unwrap()).unwrap();
    }
    path
}

/// The app launched with its window kept at `path`: the window opened as that file has it,
/// then `roots` listed as this machine's host lists them and git their worktrees, as they are
/// once the app has started. The window and its shell.
fn launched(
    path: &Path,
    roots: &[&Path],
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>) {
    cx.executor().allow_parking();
    cx.update(init);
    opened(path, roots, cx)
}

/// [`launched`] once the app runs: a window opened again, as the Dock opens one.
fn opened(
    path: &Path,
    roots: &[&Path],
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>) {
    let (window, shell) = kept_window(path, cx);
    list_here(&shell, roots, cx);
    shell.update(cx, |shell, cx| {
        shell.restore_terminals(cx);
        shell.follow_chats(cx);
        cx.notify();
    });
    cx.run_until_parked();
    (window, shell)
}

/// What the file holds once the write coming is done.
fn written(path: &Path, cx: &mut TestAppContext) -> Kept {
    cx.run_until_parked();
    cx.executor().advance_clock(SAVE_DELAY);
    cx.run_until_parked();
    read_file(path)
}

/// Where the tab with pane `pane` is, as `(project, branch, tab)`.
fn at(shell: &Entity<Shell>, pane: u64, cx: &TestAppContext) -> (usize, usize, usize) {
    let found = cx.read(|cx| shell.read(cx).workspace.find_pane(|found| found.id == pane));
    found.expect("the pane is open").0
}

/// The tabs of the checkout at `root`, each by its panes' titles, and the place of the one
/// shown.
fn tabs_of(shell: &Entity<Shell>, root: &Path, cx: &TestAppContext) -> (Vec<Vec<String>>, usize) {
    cx.read(|cx| {
        let workspace = &shell.read(cx).workspace;
        let checkout = Seat::here(root);
        let (project, branch) = workspace.unit_at(&checkout).expect("the checkout is listed");
        let unit = &workspace.projects[project].branches[branch];
        let titles = |tab: &crate::model::Tab| {
            (tab.panes().into_iter())
                .map(|pane| pane.title.to_string())
                .collect()
        };
        (unit.tabs().iter().map(titles).collect(), unit.shown().expect("a tab shown"))
    })
}

#[test]
fn an_agents_page_is_kept_as_one_and_any_other_as_before() {
    let agents = KeptPane::Page {
        url: "https://agent.example/".into(),
        title: "Agent".into(),
        by_agent: true,
        session: koyo_browser_ipc::Session::default(),
    };
    let json = serde_json::to_value(&agents).unwrap();
    assert_eq!(json["byAgent"], true);
    assert_eq!(serde_json::from_value::<KeptPane>(json).unwrap(), agents);
    let persons = KeptPane::Page {
        url: "https://mail.example/".into(),
        title: "Mail".into(),
        by_agent: false,
        session: koyo_browser_ipc::Session::default(),
    };
    let persons = serde_json::to_value(persons).unwrap();
    assert!(persons.get("byAgent").is_none(), "{persons}");
    let before = serde_json::json!({ "kind": "page", "url": "https://mail.example/" });
    let KeptPane::Page { by_agent, .. } = serde_json::from_value(before).unwrap() else {
        panic!("a page");
    };
    assert!(!by_agent);
}

#[test]
fn the_file_reads_back_what_was_written() {
    let app = Path::new("/src/app");
    let feature = Path::new("/src/app-feature");
    let member = DeviceId::from_bytes([1; 32]);
    let there = Seat {
        host: HostId::Member(member),
        path: app.to_owned(),
    };
    let terminal = KeptTree::Pane(KeptPane::Terminal {
        handle: koyo_term_control::Handle("term_01".into()),
        name: "zsh".into(),
        name_from: koyo_term_control::NameFrom::Made,
    });
    let chat = KeptTree::Pane(KeptPane::Chat {
        thread: koyo_agent::protocol::ids::ThreadId("0001".into()),
        title: "Plan".into(),
        provider: None,
    });
    let theirs = KeptWorktree {
        id: crate::place::WorktreeId("w-there".into()),
        seat: there.clone(),
        head: Head::Detached("0123456".into()),
        ..worktree(app, true, 0, &[KeptTree::Pane(KeptPane::NewChat)])
    };
    let mut held = project(
        app,
        feature,
        vec![
            worktree(
                app,
                true,
                1,
                &[
                    page("https://example.com/", "Example"),
                    split(SplitAxis::Row, 0.3, terminal, chat),
                ],
            ),
            worktree(
                feature,
                false,
                0,
                &[
                    KeptTree::Pane(KeptPane::NewChat),
                    KeptTree::Pane(KeptPane::Viewer {
                        path: "/src/app-feature/shot.png".into(),
                    }),
                    KeptTree::Pane(KeptPane::Editor),
                ],
            ),
            theirs,
        ],
    );
    held.key = Key::Remote {
        remote: "github.com/owner/app".into(),
    };
    held.hosts.push(there);
    let kept = Kept {
        projects: vec![held],
        ..Kept::default()
    };
    let path = file("kept-window-file", &kept);
    assert_eq!(read_file(&path), kept);
    let json: serde_json::Value = in_test(|may| crate::kept_file::read(&path, may)).unwrap();
    let project = &json["projects"][0];
    assert_eq!(project["key"], serde_json::json!({"kind": "remote", "remote": "github.com/owner/app"}));
    assert_eq!(project["name"], "app");
    assert_eq!(project["selected"], "/src/app-feature");
    assert!(project["hosts"][0].get("host").is_none(), "this machine's names no host");
    let member = serde_json::Value::from(member.to_string());
    assert_eq!(project["hosts"][1]["host"], member);
    let worktrees = &project["worktrees"];
    assert_eq!(worktrees[0]["id"], "/src/app");
    assert_eq!(worktrees[0]["main"], true);
    assert!(worktrees[1].get("main").is_none(), "left out for one that isn't");
    assert_eq!(worktrees[2]["host"], member, "another's names its host");
    assert_eq!(worktrees[2]["path"], "/src/app", "with its folder there");
    let tabs = &worktrees[0]["tabs"];
    assert_eq!(tabs[0]["kind"], "page");
    assert_eq!(tabs[0]["url"], "https://example.com/");
    assert_eq!(tabs[1]["axis"], "row");
    assert_eq!(tabs[1]["first"]["handle"], "term_01");
    assert_eq!(tabs[1]["second"]["thread"], "0001");
    let feature_tabs = &worktrees[1]["tabs"];
    assert_eq!(feature_tabs[0]["kind"], "newChat");
    assert_eq!(feature_tabs[1]["kind"], "viewer");
    assert_eq!(feature_tabs[1]["path"], "/src/app-feature/shot.png");
    assert_eq!(feature_tabs[2], serde_json::json!({ "kind": "editor" }));
}

/// Tabs of a kind this build doesn't know, a later build's or an earlier one's (a file's and the
/// diffs'), read back as of no kind; a worktree that names no host is this machine's; and a file
/// that isn't one, or isn't there, is nothing.
#[test]
fn unknown_tabs_read_back_as_of_no_kind_and_a_bad_file_as_nothing() {
    let path = file("kept-window-file-unknown", &Kept::default());
    let later = serde_json::json!({"projects": [{
        "key": {"kind": "minted", "id": "k"}, "name": "a", "hosts": [{"path": "/a"}],
        "worktrees": [{"id": "w", "path": "/a", "head": {"branch": "main"},
            "tabs": [
                {"kind": "file", "path": "/a/README.md"}, {"kind": "changes"},
                {"kind": "canvas", "board": 7}
            ]}],
    }]});
    std::fs::write(&path, later.to_string()).unwrap();
    let read = read_file(&path);
    let worktree = &read.projects[0].worktrees[0];
    let unknown = KeptTree::Pane(KeptPane::Unknown);
    assert_eq!(
        worktree.tabs,
        [unknown.clone(), unknown.clone(), unknown],
        "a file's and the diffs' tabs of an older build, as a kind of a later one"
    );
    assert_eq!(worktree.shown, 0);
    assert_eq!(worktree.seat.host, HostId::This, "one naming no host is this machine's");

    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(read_file(&path), Kept::default());
    assert_eq!(
        read_file(&path.with_file_name("none.json")),
        Kept::default()
    );
}

#[gpui_kit::test]
fn the_file_follows_the_window_as_tabs_open_split_resize_and_close(cx: &mut TestAppContext) {
    let root = repo("kept-window-follow", &[("README.md", "hi\n")]);
    let path = file("kept-window-follow-file", &Kept::default());
    let (window, shell) = launched(&path, &[&root], cx);
    select(&shell, &root, cx);

    let example = open_page(window, &shell, Some("https://example.com/"), cx);
    shell.update(cx, |shell, cx| shell.new_tab(NewPane::Chat, cx));
    let docs = page("https://example.com/", "example.com");
    let new_chat = KeptTree::Pane(KeptPane::NewChat);
    assert_eq!(
        written(&path, cx),
        main_with(&root, 1, &[docs.clone(), new_chat.clone()]),
        "in order, a chat with nothing sent yet among them, the one shown noted"
    );

    shell.update(cx, |shell, cx| {
        let unit = shell.workspace.branch_mut().unwrap();
        assert!(unit.drop_tab(1, example, Edge::Right));
        cx.notify();
    });
    let halves = split(SplitAxis::Row, 0.5, docs.clone(), new_chat.clone());
    assert_eq!(written(&path, cx), main_with(&root, 0, &[halves]));
    shell.update(cx, |shell, cx| {
        let unit = shell.workspace.branch_mut().unwrap();
        unit.tabs_mut()[0].split_at_mut(&[]).unwrap().ratio = 0.25;
        cx.notify();
    });
    let quarter = split(SplitAxis::Row, 0.25, docs, new_chat);
    let resized = main_with(&root, 0, std::slice::from_ref(&quarter));
    assert_eq!(written(&path, cx), resized);

    let start = open_page(window, &shell, None, cx);
    assert_eq!(
        written(&path, cx),
        main_with(&root, 1, &[quarter.clone(), page("", "New tab")])
    );
    let start_at = at(&shell, start, cx);
    shell.update(cx, |shell, cx| shell.close_tab_now(start_at, cx));
    assert_eq!(written(&path, cx), main_with(&root, 0, &[quarter]));

    shell.update(cx, |shell, cx| shell.close_pane_now(example, cx));
    let alone = main_with(&root, 0, &[KeptTree::Pane(KeptPane::NewChat)]);
    assert_eq!(written(&path, cx), alone);
    shell.update(cx, |shell, cx| shell.close_tab_now((0, 0, 0), cx));
    assert_eq!(written(&path, cx), main_with(&root, 0, &[]), "closed, it's gone, the worktree kept");
    draw(window, cx);
}

#[gpui_kit::test]
fn a_device_s_tab_is_kept_by_its_device_and_the_picker_s_isnt(cx: &mut TestAppContext) {
    let root = repo("kept-window-device", &[("README.md", "hi\n")]);
    let path = file("kept-window-device-file", &Kept::default());
    let (window, shell) = launched(&path, &[&root], cx);
    select(&shell, &root, cx);
    shell.update(cx, |shell, cx| {
        shell.device_pane(Some(iphone("UDID-K")), true, cx);
        shell.device_pane(None, true, cx);
    });
    let device = KeptTree::Pane(KeptPane::Device {
        udid: "UDID-K".into(),
        name: "iPhone 17 Pro".into(),
        ipad: false,
        phone: false,
    });
    assert_eq!(written(&path, cx), main_with(&root, 0, &[device]));
    draw(window, cx);
}

/// QU7: a device's tab brought back starts nothing, a simulator being gigabytes; its Start
/// starts it (here, with no host under test, the start is tried and fails).
#[gpui_kit::test]
fn a_device_s_tab_brought_back_starts_nothing_until_asked(cx: &mut TestAppContext) {
    let root = repo("kept-window-device-back", &[("README.md", "hi\n")]);
    let device = KeptTree::Pane(KeptPane::Device {
        udid: "UDID-BACK".into(),
        name: "iPhone 17 Pro".into(),
        ipad: false,
        phone: false,
    });
    let path = file("kept-window-device-back-file", &main_with(&root, 0, &[device]));
    let (window, shell) = launched(&path, &[&root], cx);
    select(&shell, &root, cx);
    assert_eq!(tabs_of(&shell, &root, cx), (titles(&[&["iPhone 17 Pro"]]), 0));
    let view = cx.read(|cx| shell.read(cx).shown_device_view(cx)).expect("the device's tab");
    let link = cx.read(|cx| view.read(cx).link().cloned()).expect("its link");
    assert_eq!(cx.read(|cx| link.read(cx).state.clone()), crate::devices::State::Off);
    (gpui_kit::AppContext::update_window(cx, window, |_, window, cx| view.update(cx, |view, cx| view.start_asking(window, cx)))).expect("the window");
    let state = cx.read(|cx| link.read(cx).state.clone());
    assert!(matches!(state, crate::devices::State::Failed(_)), "{state:?}");
}

/// The pages a window brings back, whose sites' icons are read with its file at launch: each
/// checkout's, splits' sides too, each space's loose ones and the pinned ones; a start page has
/// no address.
#[test]
fn the_pages_a_window_brings_back_are_each_checkouts_each_spaces_and_the_pinned_ones() {
    let root = Path::new("/work/app");
    let chat = KeptTree::Pane(KeptPane::NewChat);
    let tabs = [
        split(SplitAxis::Row, 0.5, page("https://a.example/", "A"), chat),
        page("", "New Tab"),
        page("https://b.example/", "B"),
    ];
    let mut kept = main_with(root, 0, &tabs);
    kept.spaces = vec![super::loose::KeptSpace {
        space: 1,
        shown: None,
        tabs: vec![super::loose::KeptLoose {
            url: "https://c.example/".into(),
            title: "C".into(),
            project: Some(Seat::here(root).stand_in_key()),
            session: koyo_browser_ipc::Session::default(),
            shown_in: Vec::new(),
        }],
    }];
    let path = file("kept-addresses", &kept);
    let pinned = serde_json::json!({"version": 1, "tabs": [{"url": "https://d.example/"}]});
    std::fs::write(path.with_file_name(super::pinned::FILE), pinned.to_string()).unwrap();
    let window = in_test(|may| super::KeptWindow::at(Some(path), &Naming::default(), may));
    assert_eq!(
        window.addresses(),
        [
            "https://a.example/",
            "",
            "https://b.example/",
            "https://c.example/",
            "https://d.example/"
        ]
    );
}
