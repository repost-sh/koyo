//! Panes as the operations change them: split with a new pane or one moved, taken out into a tab
//! of their own, and closed; and files and the changes
//! opened in the worktree's Editor.

use gpui_kit::{Entity, TestAppContext};
use koyo_app_api::ErrorCode;
use serde_json::{Value, json};

use super::{call, controlled, terminal};
use crate::browser::EditorView;
use crate::editor::{At, Place, Show};
use crate::shell::Shell;
use crate::test_support::{repo, select, write};

/// The layout of the selected worktree's tab at `index`.
fn layout(listed: &Value, index: usize) -> Value {
    listed["worktrees"][0]["tabs"][index]["layout"].clone()
}

#[gpui_kit::test]
fn panes_split_detach_and_close(cx: &mut TestAppContext) {
    let root = repo("control-panes", &[("README.md", "hi\n")]);
    let rig = controlled("control-panes", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let first = call(&agent, "tab_open", json!({ "kind": "chat" }), cx).unwrap()["pane"].clone();
    let split = json!({ "split": { "pane": first, "edge": "right" }, "kind": "chat" });
    let second = call(&agent, "tab_open", split, cx).unwrap();
    assert_eq!(second["tab"], json!(0), "the new pane is in the split tab");
    let second = second["pane"].clone();
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let row = json!({ "axis": "row", "ratio": 0.5, "first": { "pane": first }, "second": { "pane": second } });
    assert_eq!(layout(&listed, 0), row);
    let third = call(&agent, "tab_open", json!({ "kind": "chat" }), cx).unwrap()["pane"].clone();
    let moved = call(
        &agent,
        "pane_split",
        json!({ "pane": first, "edge": "bottom", "move": third }),
        cx,
    )
    .unwrap();
    assert_eq!(moved["tab"], json!(0));
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    assert_eq!(
        listed["worktrees"][0]["tabs"].as_array().unwrap().len(),
        1,
        "the moved pane's tab went"
    );
    assert_eq!(layout(&listed, 0)["first"]["axis"], json!("column"));
    let refused = call(
        &agent,
        "pane_split",
        json!({ "pane": first, "edge": "left", "move": first }),
        cx,
    );
    assert_eq!(
        refused.unwrap_err().code,
        ErrorCode::InvalidInput,
        "a pane can't split itself"
    );
    let detached = call(&agent, "pane_detach", json!({ "pane": second }), cx).unwrap();
    assert_eq!(detached["tab"], json!(1), "a tab of its own right after");
    let alone = call(&agent, "pane_detach", json!({ "pane": second }), cx).unwrap();
    assert_eq!(alone["tab"], json!(1), "a pane alone stays where it is");
    call(&agent, "pane_close", json!({ "pane": third }), cx).unwrap();
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    assert_eq!(layout(&listed, 0), json!({ "pane": first }));
    let refused = call(&agent, "tab_select", json!({ "pane": 999_999 }), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
}

/// The Editor of pane `pane`, once it has its view.
fn editor_of(shell: &Entity<Shell>, pane: &Value, cx: &TestAppContext) -> Entity<EditorView> {
    let id = pane["pane"].as_u64().expect("a pane");
    cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let (at, _) = workspace.find_pane(|pane| pane.id == id)?;
        let tab = workspace.tab(at)?;
        tab.panes()
            .into_iter()
            .find(|pane| pane.id == id)?
            .editor()
            .cloned()
    })
    .expect("the Editor's view")
}

#[gpui_kit::test]
fn files_and_the_changes_open_in_the_worktrees_one_editor(cx: &mut TestAppContext) {
    let root = repo(
        "control-files",
        &[
            ("README.md", "hi\n"),
            ("src/lib.rs", "pub fn a() {}\n"),
            ("shot.png", "not drawn\n"),
        ],
    );
    write(&root, "src/lib.rs", b"pub fn a() {}\npub fn b() {}\n");
    let rig = controlled("control-files", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let readme = call(&agent, "tab_open", json!({ "kind": "editor", "file": "README.md" }), cx)
    .unwrap();
    let at = json!({ "kind": "editor", "file": root.join("src/lib.rs"), "line": 2, "column": 5 });
    let lib = call(&agent, "tab_open", at, cx).unwrap();
    assert_eq!(lib["pane"], readme["pane"], "one Editor on the worktree");
    let editor = editor_of(&rig.shell, &readme, cx);
    let place = |path: &str, at| Place {
        path: root.join(path),
        at,
    };
    let lib_at = At {
        line: 2,
        column: Some(5),
    };
    assert_eq!(
        cx.read(|cx| editor.read(cx).asked().to_vec()),
        [
            Show::File(place("README.md", None)),
            Show::File(place("src/lib.rs", Some(lib_at)))
        ]
    );
    let picture = call(&agent, "tab_open", json!({ "kind": "editor", "file": "shot.png" }), cx)
    .unwrap();
    assert_ne!(picture["pane"], readme["pane"], "a picture opens in a tab of its own");
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let panes: Vec<&Value> = (listed["worktrees"][0]["tabs"].as_array().unwrap().iter())
        .map(|tab| &tab["panes"][0])
        .collect();
    let kinds: Vec<&Value> = panes.iter().map(|pane| &pane["kind"]).collect();
    assert_eq!(kinds, [&json!("editor"), &json!("viewer")]);
    assert_eq!(panes[1]["file"], json!(root.join("shot.png")));

    let changes = call(&agent, "changes_open", json!({}), cx).unwrap();
    assert_eq!(changes["pane"], readme["pane"], "the changes open in the Editor");
    let asked = cx.read(|cx| editor.read(cx).asked().last().cloned());
    assert_eq!(asked, Some(Show::Changes), "in its Source Control");
    let _ = std::fs::remove_dir_all(root);
}

/// Each tab of the selected worktree as its panes' kinds, and its terminal group's terminals.
fn grouped_and_kinds(listed: &Value) -> (Vec<Vec<String>>, Value) {
    let tabs = listed["worktrees"][0]["tabs"].as_array().unwrap();
    let kinds = (tabs.iter())
        .map(|tab| {
            let panes = tab["panes"].as_array().unwrap().iter();
            panes
                .map(|pane| pane["kind"].as_str().unwrap().to_owned())
                .collect()
        })
        .collect();
    let group = (tabs.iter())
        .flat_map(|tab| tab["panes"].as_array().unwrap())
        .find(|pane| pane["kind"] == "terminal_group")
        .map_or(Value::Null, |pane| pane["terminals"].clone());
    (kinds, group)
}

#[gpui_kit::test]
fn a_terminal_split_beside_a_pane_is_one_of_its_own_and_its_group_stays(cx: &mut TestAppContext) {
    let root = repo("control-panes-terminal", &[("README.md", "hi\n")]);
    let rig = controlled("control-panes-terminal", &[&root], cx);
    select(&rig.shell, &root, cx);
    crate::test_support::terminals_listed(
        &rig.shell,
        &root,
        &[("term_a", "zsh"), ("term_b", "web")],
        cx,
    );
    let agent = terminal("term_1");
    let chat = call(&agent, "tab_open", json!({ "kind": "chat" }), cx).unwrap()["pane"].clone();
    let split = json!({ "split": { "pane": chat, "edge": "right" }, "kind": "terminal", "terminal": "term_b" });
    let placed = call(&agent, "tab_open", split, cx).unwrap();

    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let tabs = listed["worktrees"][0]["tabs"].as_array().unwrap();
    let kinds = grouped_and_kinds(&listed).0;
    assert_eq!(kinds, [vec!["terminal_group"], vec!["chat", "terminal"]]);
    let beside = &tabs[1]["panes"][1];
    assert_eq!((&beside["pane"], &beside["terminal"]), (&placed["pane"], &json!("term_b")));
    let group = &tabs[0]["panes"][0]["terminals"];
    assert_eq!(group, &json!([{ "terminal": "term_a", "title": "zsh" }]), "the rest stay grouped");

    let attached = call(&agent, "pane_attach", json!({ "pane": placed["pane"] }), cx).unwrap();
    assert_eq!(attached["pane"], tabs[0]["panes"][0]["pane"], "it answers the group");
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let both = json!([
        { "terminal": "term_a", "title": "zsh" },
        { "terminal": "term_b", "title": "web" },
    ]);
    assert_eq!(
        grouped_and_kinds(&listed),
        (vec![vec!["terminal_group".to_owned()], vec!["chat".to_owned()]], both)
    );
    let refused = call(&agent, "pane_attach", json!({ "pane": chat }), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput, "a chat has no group to go back to");

    let group = attached["pane"].clone();
    let out = json!({ "pane": group, "terminal": "term_a" });
    let detached = call(&agent, "pane_detach", out, cx).unwrap();
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let kinds = vec![
        vec!["terminal_group".to_owned()],
        vec!["terminal".to_owned()],
        vec!["chat".to_owned()],
    ];
    let left = json!([{ "terminal": "term_b", "title": "web" }]);
    assert_eq!(grouped_and_kinds(&listed), (kinds, left), "out into a tab after the group's");
    assert_eq!(listed["worktrees"][0]["tabs"][1]["panes"][0]["pane"], detached["pane"]);
    let stranger = json!({ "pane": group, "terminal": "term_a" });
    let refused = call(&agent, "pane_detach", stranger, cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput, "it isn't the group's any more");
}
