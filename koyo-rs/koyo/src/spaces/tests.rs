use std::path::PathBuf;

use koyo_gateway_control::DeviceId;

use super::*;
use crate::place::{HostId, Seat};
use crate::workspace_service::Heard;

fn folder(name: &str) -> PathBuf {
    PathBuf::from(format!("/src/{name}"))
}

/// The project named, held on this machine, by its key.
fn path(name: &str) -> Key {
    Seat::here(folder(name)).stand_in_key()
}

/// The worktree named, on this machine, by its id.
fn worktree(name: &str) -> WorktreeId {
    Seat::here(folder(name)).stand_in_id()
}

/// The project named, held on another host only, by its key.
fn elsewhere(name: &str) -> Key {
    let seat = Seat {
        host: HostId::Member(DeviceId::from_bytes([1; 32])),
        path: folder(name),
    };
    seat.stand_in_key()
}

/// The projects named, on this machine, as the window lists them.
fn listed(names: &[&str]) -> Vec<Key> {
    names.iter().map(|name| path(name)).collect()
}

/// The projects named as this machine's service lists them.
fn on_this(names: &[&str]) -> Heard {
    let projects: Vec<_> = (names.iter())
        .map(|name| Seat::here(folder(name)).stand_in_project())
        .collect();
    Heard::listing(HostId::This, &projects)
}

/// Settings whose spaces take the projects named, as the window lists them, their host not heard
/// from yet.
fn settings(names: &[&str]) -> Settings {
    let mut settings = Settings::default();
    settings.reconcile_spaces(&listed(names), &Heard::default());
    settings
}

/// What the app knows as it starts, before any host is heard: the window kept the projects
/// named, on this machine, and `api` on another host.
fn kept() -> Heard {
    let mut heard = Heard::default();
    for name in ["app", "site", "docs"] {
        heard.kept((&path(name), name), [HostId::This]);
    }
    heard.kept((&elsewhere("api"), "api"), [HostId::Member(DeviceId::from_bytes([1; 32]))]);
    heard
}

/// The id of the space at `at`.
fn id(settings: &Settings, at: usize) -> u64 {
    settings.spaces[at].id
}

#[test]
fn projects_from_before_spaces_all_join_a_first_space() {
    let settings = settings(&["app", "site"]);
    assert_eq!(settings.spaces.len(), 1);
    assert_eq!(settings.spaces[0].name, "Space 1");
    assert_eq!(settings.spaces[0].projects, vec![path("app"), path("site")]);
    assert_eq!(settings.spaces[0].selected, Some(path("app")));
    assert_eq!(settings.space, 0);
}

#[test]
fn a_project_moved_to_a_space_goes_last_and_the_windows_order_orders_every_space() {
    let mut settings = settings(&["app", "site", "docs"]);
    let second = settings.add_space();
    settings.move_project(&path("docs"), second);
    settings.move_project(&path("app"), second);
    assert_eq!(
        settings.spaces[second].projects,
        vec![path("docs"), path("app")],
        "as they came"
    );
    settings.spaces[second].projects.push(elsewhere("api"));
    settings.order_spaces(&listed(&["site", "app", "docs"]));
    assert_eq!(
        settings.spaces[second].projects,
        vec![path("app"), path("docs"), elsewhere("api")],
        "as the window lists them, one it doesn't after"
    );
    settings.reconcile_spaces(&listed(&["docs", "site", "app"]), &kept());
    assert_eq!(
        settings.spaces[second].projects,
        vec![path("app"), path("docs"), elsewhere("api")],
        "a space keeps its order whatever the host's"
    );
}

#[test]
fn a_new_project_joins_the_space_shown() {
    let mut settings = settings(&["app"]);
    settings.space = settings.add_space();
    settings.reconcile_spaces(&listed(&["app", "site"]), &Heard::default());
    assert_eq!(settings.spaces[0].projects, vec![path("app")]);
    assert_eq!(settings.spaces[1].projects, vec![path("site")]);
    assert_eq!(settings.spaces[1].selected, Some(path("site")));
}

#[test]
fn a_project_its_host_was_heard_without_leaves_its_space_and_its_look() {
    let mut settings = settings(&["app", "site"]);
    settings.toggle_folded(&path("site"));
    settings.spaces[0].selected = Some(path("site"));
    settings.reconcile_spaces(&listed(&["app"]), &on_this(&["app"]));
    assert_eq!(settings.spaces[0].projects, vec![path("app")]);
    assert_eq!(settings.spaces[0].selected, Some(path("app")));
    assert!(settings.project_looks.is_empty());
}

#[test]
fn a_host_not_heard_from_yet_keeps_its_projects_in_their_spaces_and_their_looks() {
    let mut settings = settings(&["app", "site"]);
    let second = settings.add_space();
    settings.move_project(&elsewhere("api"), second);
    settings.toggle_folded(&path("site"));
    let mut heard = kept();
    settings.reconcile_spaces(&[], &heard);
    assert_eq!(settings.spaces[0].projects, vec![path("app"), path("site")]);
    assert_eq!(settings.spaces[second].projects, vec![elsewhere("api")]);
    assert!(settings.is_folded(&path("site")), "its look kept");

    heard.hear(HostId::This, &[Seat::here(folder("app")).stand_in_project()]);
    settings.reconcile_spaces(&listed(&["app"]), &heard);
    assert_eq!(settings.spaces[0].projects, vec![path("app")], "this host heard");
    assert_eq!(
        settings.spaces[second].projects,
        vec![elsewhere("api")],
        "the other not yet"
    );
}

#[test]
fn a_project_held_twice_stays_in_the_first_space_only() {
    let mut settings = settings(&["app"]);
    settings.spaces = vec![Space::named("A"), Space::named("B")];
    settings.spaces[0].projects.push(path("app"));
    settings.spaces[1].projects.push(path("app"));
    settings.reconcile_spaces(&listed(&["app"]), &Heard::default());
    assert_eq!(settings.spaces[0].projects, vec![path("app")]);
    assert!(settings.spaces[1].projects.is_empty());
}

#[test]
fn a_project_moves_to_another_space_and_its_old_space_shows_another() {
    let mut settings = settings(&["app", "site"]);
    let to = settings.add_space();
    settings.move_project(&path("app"), to);
    assert_eq!(settings.spaces[0].projects, vec![path("site")]);
    assert_eq!(settings.spaces[0].selected, Some(path("site")));
    assert_eq!(settings.spaces[1].projects, vec![path("app")]);
    assert_eq!(settings.spaces[1].selected, Some(path("app")));
}

#[test]
fn new_spaces_take_the_lowest_free_number() {
    let mut settings = settings(&[]);
    settings.add_space();
    settings.spaces[0].name = "Work".into();
    let third = settings.add_space();
    assert_eq!(settings.spaces[third].name, "Space 1");
    assert_eq!(settings.spaces[1].name, "Space 2");
}

#[test]
fn deleting_a_space_moves_its_projects_or_removes_them() {
    let mut settings = settings(&["app", "site", "docs"]);
    let second = settings.add_space();
    settings.move_project(&path("site"), second);
    let third = settings.add_space();
    settings.move_project(&path("docs"), third);
    settings.space = third;
    let (first, second, third) = (id(&settings, 0), id(&settings, second), id(&settings, third));

    let removed = settings.delete_space(second, Leftovers::MoveTo(first));
    assert!(removed.is_empty());
    assert_eq!(settings.spaces.len(), 2);
    assert_eq!(settings.spaces[0].projects, vec![path("app"), path("site")]);
    assert_eq!(settings.shown_space_id(), third);

    assert!(
        settings.delete_space(third, Leftovers::MoveTo(third)).is_empty(),
        "not into itself"
    );
    assert!(
        settings.delete_space(third, Leftovers::MoveTo(second)).is_empty(),
        "not into a space that's gone"
    );
    assert_eq!(settings.spaces.len(), 2);

    let removed = settings.delete_space(third, Leftovers::Remove);
    assert_eq!(removed, vec![path("docs")]);
    assert_eq!(settings.spaces.len(), 1);
    assert_eq!(settings.shown_space_id(), first);
}

#[test]
fn a_space_is_deleted_by_its_id_wherever_it_has_moved() {
    let mut settings = settings(&["app", "site"]);
    let second = settings.add_space();
    settings.move_project(&path("site"), second);
    let (first, second) = (id(&settings, 0), id(&settings, second));
    settings.move_space(1, 0);
    let removed = settings.delete_space(second, Leftovers::MoveTo(first));
    assert!(removed.is_empty());
    assert_eq!(settings.spaces.len(), 1);
    assert_eq!(settings.spaces[0].id, first);
    assert_eq!(settings.spaces[0].projects, vec![path("app"), path("site")]);
}

#[test]
fn a_space_moves_among_the_others_the_space_shown_staying_shown_and_the_order_kept() {
    let mut settings = settings(&[]);
    settings.add_space();
    settings.add_space();
    let names = |settings: &Settings| -> Vec<String> {
        (settings.spaces.iter())
            .map(|space| space.name.clone())
            .collect()
    };
    let shown = |settings: &Settings| settings.shown_space().map(|space| space.name.clone());
    settings.space = 1;

    settings.move_space(0, 2);
    assert_eq!(names(&settings), ["Space 2", "Space 3", "Space 1"]);
    assert_eq!(shown(&settings).as_deref(), Some("Space 2"), "the space shown stays");
    settings.move_space(0, 1);
    assert_eq!(names(&settings), ["Space 3", "Space 2", "Space 1"]);
    assert_eq!(shown(&settings).as_deref(), Some("Space 2"), "moved itself");
    settings.move_space(2, 0);
    assert_eq!(names(&settings), ["Space 1", "Space 3", "Space 2"]);
    assert_eq!(shown(&settings).as_deref(), Some("Space 2"));
    settings.move_space(1, 3);
    assert_eq!(names(&settings), ["Space 1", "Space 3", "Space 2"], "no such place");

    let json = serde_json::to_vec(&settings).unwrap();
    let read: Settings = serde_json::from_slice(&json).unwrap();
    assert_eq!(names(&read), ["Space 1", "Space 3", "Space 2"], "for the next launch");
    assert_eq!(shown(&read).as_deref(), Some("Space 2"));
}

#[test]
fn the_last_space_is_never_deleted() {
    let mut settings = settings(&["app"]);
    let only = id(&settings, 0);
    assert!(settings.delete_space(only, Leftovers::Remove).is_empty());
    assert_eq!(settings.spaces.len(), 1);
    assert_eq!(settings.spaces[0].projects, vec![path("app")]);
}

#[test]
fn a_projects_worktrees_keep_their_order_until_git_no_longer_lists_them() {
    let mut settings = settings(&["app"]);
    let project = path("app");
    let (app, feat, fix) = (worktree("app"), worktree("app-feat"), worktree("app-fix"));
    assert!(settings.worktree_order(&project).is_empty(), "git's order");
    settings.set_worktree_order(&project, vec![fix.clone(), app.clone(), feat.clone()]);
    settings.reconcile_spaces(&listed(&["app"]), &on_this(&["app"]));
    assert_eq!(
        settings.worktree_order(&project),
        [fix.clone(), app.clone(), feat]
    );
    settings.keep_worktrees(&project, &[app.clone(), fix.clone()]);
    assert_eq!(settings.worktree_order(&project), [fix, app]);
    settings.set_worktree_order(&project, Vec::new());
    assert!(settings.project_looks.is_empty());
}

#[test]
fn spaces_survive_a_round_trip() {
    let mut settings = settings(&["app"]);
    settings.set_worktree_order(&path("app"), vec![worktree("app-feat"), worktree("app")]);
    settings.toggle_folded(&path("app"));
    let json = serde_json::to_value(&settings).unwrap();
    let key = serde_json::json!({ "kind": "minted", "id": "/src/app" });
    assert_eq!(json["spaces"][0]["projects"][0], key, "by its key");
    assert_eq!(json["project_looks"][0]["project"], key);
    assert_eq!(json["project_looks"][0]["worktrees"], serde_json::json!(["/src/app-feat", "/src/app"]));
    let read: Settings = serde_json::from_value(json).unwrap();
    assert_eq!(read, settings);
    let older: Settings =
        serde_json::from_str(r#"{ "spaces": [{ "name": "Work", "icon": "rocket" }] }"#).unwrap();
    assert_eq!(older.spaces[0].name, "Work");
    let looked = r#"{ "project_looks": [{ "project": { "kind": "minted", "id": "/src/app" } }] }"#;
    let older: Settings = serde_json::from_str(looked).unwrap();
    assert!(older.worktree_order(&path("app")).is_empty());
    assert!(!older.is_folded(&path("app")));
}

#[test]
fn a_project_folds_and_opens_again_and_forgets_it_once_open() {
    let mut settings = settings(&["app"]);
    let app = path("app");
    assert!(!settings.is_folded(&app));
    settings.toggle_folded(&app);
    assert!(settings.is_folded(&app));
    settings.toggle_folded(&app);
    assert!(!settings.is_folded(&app), "open again");
    assert!(settings.project_looks.is_empty(), "nothing's kept of an open project");
}

#[test]
fn a_project_held_by_another_host_only_has_a_space_and_a_look_of_its_own_by_its_key() {
    let mut settings = settings(&["app"]);
    let (here, there) = (path("app"), elsewhere("app"));
    let second = settings.add_space();
    settings.move_project(&there, second);
    assert_eq!((settings.space_of(&here), settings.space_of(&there)), (Some(0), Some(second)));
    settings.toggle_folded(&there);
    settings.set_worktree_order(&there, vec![worktree("app-feat")]);
    assert!(settings.is_folded(&there) && !settings.is_folded(&here));
    assert!(settings.worktree_order(&here).is_empty());
    let json = serde_json::to_value(&settings).unwrap();
    let key = serde_json::to_value(&there).unwrap();
    assert_eq!(json["spaces"][second]["projects"][0], key);
    assert_eq!(json["project_looks"][0]["project"], key);
    let read: Settings = serde_json::from_value(json).unwrap();
    assert_eq!(read, settings);
}
