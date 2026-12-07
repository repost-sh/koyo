use std::path::{Path, PathBuf};

use gpui_kit::TestAppContext;

use super::*;
use crate::blocking::in_test;
use crate::place::Seat;
use crate::test_support::scratch;

/// The key a stand-in gives the project whose main checkout is `root`.
fn key(root: &str) -> Key {
    Seat::here(root).stand_in_key()
}

/// `projects` by key, each with its folder's name, as Settings → Browser lists them.
fn known(projects: &[&str]) -> Vec<(Key, String)> {
    (projects.iter())
        .map(|root| (key(root), Seat::here(*root).stand_in_project_name()))
        .collect()
}

#[test]
fn a_page_outside_any_project_is_on_default() {
    let profiles = Profiles::default();
    assert_eq!(profiles.page(None, By::Person), DEFAULT);
    assert_eq!(profiles.of(&key("/work/app")), DEFAULT);
    assert_eq!(profiles.name(DEFAULT), "Default");
}

#[test]
fn each_project_had_a_stable_profile_of_its_own() {
    let a = own(Path::new("/work/koyo"));
    assert_eq!(a, own(Path::new("/work/koyo")));
    assert_ne!(a, own(Path::new("/work/other")));
    assert!(a.starts_with("koyo-"));
    assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
}

#[test]
fn a_project_is_on_default_until_put_on_another() {
    let mut profiles = Profiles::default();
    let projects = known(&["/work/app"]);
    let app = &key("/work/app");
    assert_eq!(profiles.of(app), DEFAULT);
    let work = profiles.make("Work");
    profiles.set(app, &work);
    assert_eq!(profiles.of(app), work);
    let on: Vec<&Key> = profiles.on(&work, &projects).map(|(key, _)| key).collect();
    assert_eq!(on, [app]);
    assert_eq!(profiles.on(DEFAULT, &projects).count(), 0);
    let json = serde_json::to_value(&profiles).unwrap();
    let listed = serde_json::json!([{"project": {"kind": "minted", "id": "/work/app"}, "profile": work}]);
    assert_eq!(json["projects"], listed, "a list by key, not a map");
    profiles.set(app, DEFAULT);
    assert_eq!(profiles.of(app), DEFAULT);
    assert!(profiles.projects.is_empty());
}

#[test]
fn a_profile_made_has_a_folder_no_other_had() {
    let mut profiles = Profiles::default();
    let a = profiles.make("Work ✨");
    let b = profiles.make("Work ✨");
    let blank = profiles.make("  ✨ ");
    assert_ne!(a, b);
    assert!(a.starts_with("work-") && blank.starts_with("profile-"));
    for id in [&a, &b, &blank] {
        assert!(
            id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "{id}"
        );
    }
    assert_eq!(profiles.name(&a), "Work ✨");
    let names: Vec<&str> = profiles.all().map(|(_, name)| name).collect();
    assert_eq!(names, ["Default", "Work ✨", "Work ✨", "✨"]);
}

#[test]
fn default_keeps_its_name_and_stays() {
    let mut profiles = Profiles::default();
    let work = profiles.make("Work");
    profiles.rename(DEFAULT, "Mine");
    profiles.rename(&work, "  ");
    assert_eq!(profiles.name(DEFAULT), "Default");
    assert_eq!(profiles.name(&work), "Work");
    profiles.rename(&work, " Client ");
    assert_eq!(profiles.name(&work), "Client");
    profiles.delete(DEFAULT);
    assert!(profiles.has(DEFAULT));
}

#[test]
fn a_profile_deleted_puts_its_projects_on_default() {
    let mut profiles = Profiles::default();
    let (a, b) = (&key("/work/a"), &key("/work/b"));
    let work = profiles.make("Work");
    let home = profiles.make("Home");
    profiles.set(a, &work);
    profiles.set(b, &home);
    profiles.delete(&work);
    assert!(!profiles.has(&work));
    assert_eq!(profiles.of(a), DEFAULT);
    assert_eq!(profiles.of(b), home);
    profiles.set(b, "gone-1");
    assert_eq!(profiles.of(b), DEFAULT);
}

#[test]
fn each_projects_own_profile_is_brought_over_with_its_sign_ins() {
    let roots = ["/work/colosso", "/work/agents", "/work/named"];
    let projects: Vec<(PathBuf, Key, String)> = (roots.iter())
        .map(|root| (PathBuf::from(root), key(root), Seat::here(*root).stand_in_project_name()))
        .collect();
    let colosso = own(Path::new("/work/colosso"));
    let named = own(Path::new("/work/named"));
    let kept = [colosso.clone(), named.clone(), DEFAULT.into()];
    let mut profiles = Profiles::default();
    profiles.bring_over(&projects, |id| kept.iter().any(|kept| kept == id));
    assert_eq!(profiles.of(&key("/work/colosso")), colosso);
    assert_eq!(profiles.name(&colosso), "colosso");
    assert_eq!(profiles.of(&key("/work/named")), named);
    assert_eq!(profiles.name(&named), "named");
    assert_eq!(profiles.of(&key("/work/agents")), DEFAULT);
    assert_eq!(profiles.made.len(), 2);
    profiles.set(&key("/work/colosso"), &named);
    profiles.bring_over(&projects, |_| true);
    assert_eq!(profiles.of(&key("/work/colosso")), named, "one on a profile is left be");
}

#[test]
fn agents_pages_are_the_projects_or_the_agents_profiles_as_the_person_has_them() {
    let mut profiles = Profiles::default();
    let app = &key("/work/app");
    let work = profiles.make("Work");
    profiles.set(app, &work);
    assert_eq!(profiles.agents, AgentPages::Shared);
    assert_eq!(profiles.page(Some(app), By::Agent), work);
    assert_eq!(profiles.page(Some(app), By::Person), work);
    profiles.agents = AgentPages::Separate;
    assert_eq!(profiles.page(Some(app), By::Agent), AGENTS);
    assert_eq!(profiles.page(None, By::Agent), AGENTS);
    assert_eq!(profiles.page(Some(app), By::Person), work);
    assert_eq!(profiles.name(AGENTS), "Agents");
    assert!(!profiles.has(AGENTS));
    assert!(profiles.all().all(|(id, _)| id != AGENTS));
    profiles.set(app, AGENTS);
    assert_eq!(profiles.of(app), DEFAULT);
    profiles.rename(AGENTS, "Bots");
    profiles.delete(AGENTS);
    assert_eq!(profiles.name(AGENTS), "Agents");
    assert!(
        AGENTS
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    );
    let json = serde_json::to_value(&profiles).unwrap();
    assert_eq!(json["agents"], "separate");
    let back: Profiles = serde_json::from_value(json).unwrap();
    assert_eq!(back.agents, AgentPages::Separate);
    let before: Profiles = serde_json::from_str(r#"{"made": [], "projects": []}"#).unwrap();
    assert_eq!(before.agents, AgentPages::Shared);
}

#[gpui_kit::test]
fn the_profiles_come_back_from_their_file(cx: &mut TestAppContext) {
    cx.update(crate::test_support::init_settings);
    let colosso = key("/work/colosso");
    let file = scratch("browser-profiles").join(FILE);
    cx.update(|cx| in_test(|may| open(Some(file.clone()), &Naming::default(), may, cx)));
    cx.update(|cx| {
        update(cx, |profiles| {
            let work = profiles.make("Work");
            profiles.set(&colosso, &work);
        });
    });
    let changed = cx.read(|cx| get(cx).clone());
    cx.update(|cx| kept_file::write_due(due(cx), cx));
    cx.run_until_parked();
    assert_eq!(in_test(|may| kept_file::read::<Profiles>(&file, may)).as_ref(), Some(&changed));
    cx.update(|cx| in_test(|may| open(Some(file.clone()), &Naming::default(), may, cx)));
    assert_eq!(cx.read(|cx| get(cx).clone()), changed);
    assert_ne!(cx.read(|cx| get(cx).of(&colosso).to_owned()), DEFAULT);
}

#[gpui_kit::test]
fn an_open_page_moves_with_its_projects_profile(cx: &mut TestAppContext) {
    use gpui_kit::{AppContext as _, px, size};

    use crate::browser::BrowserView;
    use crate::browser::host::Browsers;
    use crate::test_support::in_window;

    cx.update(crate::test_support::init);
    let app = &key("/work/app");
    let page = |cx: &mut TestAppContext| {
        in_window(size(px(800.), px(600.)), cx, |window, cx| {
            cx.new(|cx| BrowserView::new("https://example.com/".into(), Some(app), window, cx))
        })
        .1
    };
    let put_on = |cx: &mut TestAppContext, id: &str| {
        cx.update(|cx| update(cx, |profiles| profiles.set(app, id)));
    };
    let epoch = cx.update(|cx| Browsers::global(cx).read(cx).epoch());
    let moved = |view: &gpui_kit::Entity<BrowserView>, cx: &mut TestAppContext| {
        view.read_with(cx, |view, cx| view.profile_moved(epoch, cx))
    };
    let work = cx.update(|cx| {
        let mut work = String::new();
        update(cx, |profiles| work = profiles.make("Work"));
        work
    });

    let open = page(cx);
    open.update(cx, BrowserView::pretend_opened);
    assert!(!moved(&open, cx));
    put_on(cx, &work);
    assert!(moved(&open, cx));
    put_on(cx, DEFAULT);
    assert!(!moved(&open, cx));

    let unopened = page(cx);
    put_on(cx, &work);
    assert!(!moved(&unopened, cx));

    let agents = |cx: &mut TestAppContext, pages: AgentPages| {
        cx.update(|cx| update(cx, |profiles| profiles.agents = pages));
    };
    let (agents_page, persons_page) = (page(cx), page(cx));
    agents_page.update(cx, |view, cx| {
        view.made_by(By::Agent);
        view.pretend_opened(cx);
    });
    persons_page.update(cx, BrowserView::pretend_opened);
    assert!(!moved(&agents_page, cx) && !moved(&persons_page, cx));
    agents(cx, AgentPages::Separate);
    assert!(moved(&agents_page, cx));
    assert!(!moved(&persons_page, cx));
    agents(cx, AgentPages::Shared);
    assert!(!moved(&agents_page, cx));
}
