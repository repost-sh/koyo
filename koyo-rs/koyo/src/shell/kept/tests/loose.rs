//! The loose pages kept with the window (`docs/sidebar.md` 11, `docs/browser.md` 2): each
//! space's in the window's file, by the space's id, and back in a new window, the one each space
//! showed shown; a file from before them reads as it did.

use gpui_kit::{AppContext as _, TestAppContext};

use super::super::loose::{KeptLoose, KeptSpace};
use super::pinned::relaunched;
use super::{Kept, launched, read_file, written};
use crate::model::Win;
use crate::place::{Key, Seat};
use crate::settings::{self, LoosePages};
use crate::test_support::{draw, open_page, repo, scratch, select};

fn kept(url: &str, title: &str, project: Option<Key>) -> KeptLoose {
    KeptLoose {
        url: url.into(),
        title: title.into(),
        project,
        session: koyo_browser_ipc::Session::default(),
        shown_in: Vec::new(),
        window: None,
    }
}

#[test]
fn the_windows_file_keeps_each_spaces_loose_pages_and_one_from_before_them_still_reads() {
    let spaces = vec![KeptSpace {
        space: 2,
        shown: Some(1),
        tabs: vec![
            kept("https://mail.example.com/", "Inbox", None),
            kept("http://localhost:3000/", "App", Some(Seat::here("/src/app").stand_in_key())),
        ],
    }];
    let window = Kept {
        spaces,
        ..Kept::default()
    };
    let path = scratch("kept-loose-file").join("window.json");
    std::fs::write(&path, crate::kept_file::encode(&window).unwrap()).unwrap();
    assert_eq!(read_file(&path), window);
    let json: serde_json::Value =
        crate::blocking::in_test(|may| crate::kept_file::read(&path, may)).unwrap();
    assert_eq!(json["spaces"][0]["space"], 2);
    assert_eq!(json["spaces"][0]["shown"], 1);
    assert_eq!(
        json["spaces"][0]["tabs"][0]["url"],
        "https://mail.example.com/"
    );
    assert!(json["spaces"][0]["tabs"][0].get("project").is_none(), "of no project");
    let app = serde_json::json!({"kind": "minted", "id": "/src/app"});
    assert_eq!(json["spaces"][0]["tabs"][1]["project"], app, "by its key");

    let none = serde_json::to_value(Kept::default()).unwrap();
    assert!(none.get("spaces").is_none(), "{none}");
    std::fs::write(&path, r#"{"projects":[]}"#).unwrap();
    assert_eq!(read_file(&path), Kept::default());
    std::fs::write(
        &path,
        r#"{"projects":[],"spaces":[{"space":1,"tabs":[{"url":"https://a.example/"}]}]}"#,
    )
    .unwrap();
    let read = read_file(&path);
    assert_eq!(read.spaces[0].tabs, [kept("https://a.example/", "", None)]);
    assert_eq!(read.spaces[0].shown, None);
}

#[gpui_kit::test]
fn loose_pages_come_back_in_their_spaces_with_the_one_each_showed(cx: &mut TestAppContext) {
    let root = repo("kept-loose-back", &[("README.md", "hi\n")]);
    let window_file = scratch("kept-loose-back-file").join("window.json");
    let (window, shell) = launched(&window_file, &[&root], cx);
    let ids = cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.loose_pages = LoosePages::PerSpace;
            settings.add_space();
        });
        let spaces = &settings::get(cx).spaces;
        (spaces[0].id, spaces[1].id)
    });
    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.show_space(0, cx));
    });
    select(&shell, &root, cx);
    let (first, second) = cx
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let mut open = |url: &str| {
                    let opened = shell.open_page(Some(url.into()), (true, false), None, window, cx);
                    opened.expect("a loose page opens with no checkout to open it on")
                };
                let first = open("https://a.example/");
                let second = open("https://b.example/");
                shell.show_tab_holding(first, cx);
                (first, second)
            })
        })
        .unwrap();
    assert_ne!(first, second);
    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.show_space(1, cx));
    });
    open_page(window, &shell, Some("https://c.example/"), cx);
    draw(window, cx);

    let file = written(&window_file, cx);
    let page = |url: &str, title: &str| kept(url, title, None);
    let expected = vec![
        KeptSpace {
            space: ids.0,
            shown: Some(0),
            tabs: vec![
                page("https://a.example/", "a.example"),
                page("https://b.example/", "b.example"),
            ],
        },
        KeptSpace {
            space: ids.1,
            shown: Some(0),
            tabs: vec![page("https://c.example/", "c.example")],
        },
    ];
    assert_eq!(file.spaces, expected);

    let back = relaunched(&window_file, &[&root], cx);
    let loose = |cx: &TestAppContext| {
        cx.read(|cx| {
            let workspace = &back.read(cx).shared.read(cx).workspace;
            let pages = (workspace.loose(Win::Main).into_iter())
                .map(|page| page.tab.first().address().unwrap_or_default().to_owned());
            (pages.collect::<Vec<_>>(), workspace.loose_shown(Win::Main))
        })
    };
    assert_eq!(loose(cx), (vec!["https://c.example/".to_owned()], Some(0)));
    back.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.show_space(0, cx));
    });
    let both = vec![
        "https://a.example/".to_owned(),
        "https://b.example/".to_owned(),
    ];
    assert_eq!(loose(cx), (both, Some(0)));
    let profile = cx.read(|cx| {
        back.read(cx).shared.read(cx).workspace.loose(Win::Main)[0]
            .project
            .clone()
    });
    assert_eq!(profile, None);

    let mut orphaned = file;
    orphaned.spaces[1].space = 99;
    std::fs::write(&window_file, crate::kept_file::encode(&orphaned).unwrap()).unwrap();
    let again = relaunched(&window_file, &[&root], cx);
    let count = cx.read(|cx| {
        again
            .read(cx)
            .shared
            .read(cx)
            .workspace
            .loose(Win::Main)
            .len()
    });
    assert_eq!(
        count, 3,
        "the first space's two, and the one from the space that's gone"
    );
}

#[gpui_kit::test]
fn shared_loose_pages_come_back_shared_in_their_order_and_each_in_its_space_per_space(
    cx: &mut TestAppContext,
) {
    let root = repo("kept-loose-shared", &[("README.md", "hi\n")]);
    let window_file = scratch("kept-loose-shared-file").join("window.json");
    let (window, shell) = launched(&window_file, &[&root], cx);
    let ids = cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.loose_pages = LoosePages::Shared;
            settings.add_space();
        });
        let spaces = &settings::get(cx).spaces;
        (spaces[0].id, spaces[1].id)
    });
    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.show_space(0, cx));
    });
    select(&shell, &root, cx);
    let opened = |url: &'static str, cx: &mut TestAppContext| {
        (cx.update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let opened = shell.open_page(Some(url.into()), (true, false), None, window, cx);
                opened.expect("a loose page opens with no checkout to open it on")
            })
        }))
        .unwrap()
    };
    let a = opened("https://a.example/", cx);
    opened("https://c.example/", cx);
    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.show_space(1, cx));
        shell.show_tab_holding(a, cx);
    });
    opened("https://b.example/", cx);
    shell.update(cx, |shell, cx| shell.show_tab_holding(a, cx));
    draw(window, cx);

    let file = written(&window_file, cx);
    let filed: Vec<_> = (file.spaces.iter())
        .map(|kept| (kept.space, kept.shown, kept.tabs.len()))
        .collect();
    assert_eq!(
        filed,
        [(ids.0, None, 1), (ids.1, None, 1), (ids.0, Some(0), 1)],
        "each page under its own space, as a build before reads them"
    );
    assert_eq!(
        file.spaces[0].tabs[0].shown_in,
        [ids.1],
        "a, shown in the other space"
    );

    let addresses = |shell: &gpui_kit::Entity<crate::shell::Shell>, cx: &TestAppContext| {
        cx.read(|cx| {
            let workspace = &shell.read(cx).shared.read(cx).workspace;
            let pages = (workspace.loose(Win::Main).into_iter())
                .map(|page| page.tab.first().address().unwrap_or_default().to_owned());
            (pages.collect::<Vec<_>>(), workspace.loose_shown(Win::Main))
        })
    };
    let all = [
        "https://a.example/",
        "https://b.example/",
        "https://c.example/",
    ]
    .map(String::from);
    let back = relaunched(&window_file, &[&root], cx);
    assert_eq!(addresses(&back, cx), (all.to_vec(), Some(0)), "a, shown");
    back.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.show_space(0, cx));
    });
    assert_eq!(
        addresses(&back, cx),
        (all.to_vec(), Some(0)),
        "a, still shown in the other space, as a pinned page would be"
    );

    for open in [&shell, &back] {
        open.update(cx, |shell, cx| {
            (shell.shared).update(cx, |shared, _| shared.workspace.select_project(None));
        });
    }
    cx.update(|cx| settings::update(cx, |settings| settings.loose_pages = LoosePages::PerSpace));
    let apart = relaunched(&window_file, &[&root], cx);
    apart.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.show_space(1, cx));
    });
    assert_eq!(
        addresses(&apart, cx),
        (vec!["https://b.example/".to_owned()], None),
        "it showed a, which is the other space's"
    );
    apart.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.show_space(0, cx));
    });
    let first = vec![
        "https://a.example/".to_owned(),
        "https://c.example/".to_owned(),
    ];
    assert_eq!(addresses(&apart, cx), (first, Some(1)));
}

#[gpui_kit::test]
fn a_loose_page_torn_off_comes_back_in_a_window_of_its_own(cx: &mut TestAppContext) {
    let root = repo("kept-loose-torn", &[("README.md", "hi\n")]);
    let window_file = scratch("kept-loose-torn-file").join("window.json");
    let (window, shell) = launched(&window_file, &[&root], cx);
    select(&shell, &root, cx);
    let torn = cx
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let mut open = |url: &str| {
                    let opened = shell.open_page(Some(url.into()), (true, false), None, window, cx);
                    opened.expect("a loose page")
                };
                let torn = open("https://a.example/");
                open("https://b.example/");
                let tear =
                    |workspace: &mut crate::model::Workspace, by| workspace.tear_loose(by, torn);
                shell.tear_off(
                    tear,
                    gpui_kit::point(gpui_kit::px(300.), gpui_kit::px(200.)),
                    window,
                    cx,
                );
                torn
            })
        })
        .unwrap();
    cx.run_until_parked();
    let held = cx.read(|cx| shell.read(cx).shared.read(cx).workspace.loose_holder(torn));
    assert_eq!(held, Some(Win::Torn(1)));

    let file = written(&window_file, cx);
    let windows: Vec<(u64, Option<u64>)> = (file.page_windows.iter())
        .map(|kept| (kept.number, kept.from))
        .collect();
    assert_eq!(windows, [(1, None)], "kept, torn off the main window");
    let held: Vec<Option<u64>> = (file.spaces.iter())
        .flat_map(|space| &space.tabs)
        .map(|tab| tab.window)
        .collect();
    assert_eq!(held, [Some(1), None], "each page by the window holding it");
    assert!(file.torn.is_empty(), "no window listing a project");

    let back = relaunched(&window_file, &[&root], cx);
    let (addresses, open) = cx.read(|cx| {
        let shared = back.read(cx).shared.read(cx);
        let workspace = &shared.workspace;
        let windows: Vec<(u64, bool)> = (workspace.torn_windows().iter())
            .map(|torn| (torn.number, torn.project.is_none()))
            .collect();
        let held = |by| {
            (workspace.loose(by).into_iter())
                .map(|page| page.tab.first().address().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        };
        let open = windows
            .first()
            .is_some_and(|(number, _)| shared.window(Win::Torn(*number)).is_some());
        ((windows, held(Win::Torn(1)), held(Win::Main)), open)
    });
    assert_eq!(
        addresses,
        (
            vec![(1, true)],
            vec!["https://a.example/".to_owned()],
            vec![
                "https://a.example/".to_owned(),
                "https://b.example/".to_owned()
            ],
        ),
        "the window holding it comes back holding it, and the main window lists both"
    );
    assert!(open, "its window is open");
}
