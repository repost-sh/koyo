//! A browser tab's launcher rows: a page a tab shows is switched to, searches and suggestions
//! share the rows with the history's pages, and the page the first row visits isn't listed again.

use std::path::Path;

use gpui_kit::{App, TestAppContext};

use super::super::here::{Here, OpenTab};
use super::super::rows::{self, Act, Query};
use super::super::{Kind, Opens};
use super::place;
use crate::history;
use crate::model::PaneKind;

/// A browser tab open on `url`, titled `title`.
fn tab(pane: u64, title: &str, url: &str) -> OpenTab {
    OpenTab {
        pane,
        kind: PaneKind::Browser,
        title: title.to_owned().into(),
        url: url.to_owned(),
        device: None,
        favicon: None,
        terminal: None,
    }
}

fn browser_rows(here: &Here, typed: &str, suggested: &[String], cx: &mut App) -> Vec<rows::Row> {
    let query = Query {
        kind: Kind::Browser,
        typed,
        autofilled: None,
        here,
        suggested,
    };
    rows::rows(&query, cx)
}

#[gpui_kit::test]
#[expect(clippy::single_range_in_vec_init, reason = "one word's bytes matched")]
fn a_page_a_tab_shows_is_switched_to_and_searches_share_the_rows(cx: &mut TestAppContext) {
    cx.update(crate::test_support::init);
    let here = Here {
        place: place(Path::new("/work/app")),
        host: crate::place::HostId::This,
        tabs: vec![tab(
            7,
            "Zen Browser",
            "https://github.com/zen-browser/desktop",
        )],
        chats: Vec::new(),
        opens: Opens::Tab,
    };
    cx.update(|cx| {
        let elsewhere = place(Path::new("/elsewhere"));
        history::visited(
            "https://github.com/zen-browser/desktop",
            "Zen",
            history::How::Typed,
            &elsewhere,
            cx,
        );
        for n in 0..12 {
            let url = format!("https://zen.example/{n}");
            history::visited(
                &url,
                &format!("zen {n}"),
                history::How::Followed,
                &elsewhere,
                cx,
            );
        }
        let suggested: Vec<String> = (0..12).map(|n| format!("zen suggestion {n}")).collect();
        let rows = browser_rows(&here, "zen", &suggested, cx);
        assert_eq!(rows.len(), rows::MOST);
        assert_eq!(
            rows[0].act,
            Act::Search("zen".into()),
            "searching what's typed first"
        );
        let searches = rows
            .iter()
            .filter(|row| matches!(row.act, Act::Search(_)))
            .count();
        assert_eq!(
            searches,
            1 + 6,
            "two rows in three of those left are searches"
        );
        let switch = rows
            .iter()
            .find(|row| row.act == Act::Switch(7))
            .expect("the tab is switched to");
        assert_eq!(switch.title, "Zen Browser");
        assert_eq!(
            switch.title_matched,
            [0..3],
            "what matched in the tab's own title"
        );
        assert!(
            !rows
                .iter()
                .any(|row| row.act == Act::Visit("https://github.com/zen-browser/desktop".into()))
        );
    });
}

#[test]
fn suggestions_answer_the_words_asked_about_only() {
    let body = br#"["rust gp",["rust gpui","rust gpu programming"],[],{}]"#;
    assert_eq!(
        super::super::suggest::parse("Rust gp", body),
        Some(vec![
            "rust gpui".to_owned(),
            "rust gpu programming".to_owned()
        ])
    );
    assert_eq!(
        super::super::suggest::parse("other", body),
        None,
        "a late answer to other words"
    );
    assert_eq!(super::super::suggest::parse("x", b"not json"), None);
    assert!(!super::super::suggest::is_address("rust gpui"));
    assert!(super::super::suggest::is_address("example.com"));
    assert!(super::super::suggest::is_address("localhost:3000"));
}

#[gpui_kit::test]
fn the_page_the_first_row_visits_is_not_listed_again(cx: &mut TestAppContext) {
    cx.update(crate::test_support::init);
    let here = Here {
        place: place(Path::new("/work/app")),
        host: crate::place::HostId::This,
        tabs: Vec::new(),
        chats: Vec::new(),
        opens: Opens::Tab,
    };
    cx.update(|cx| {
        history::visited(
            "https://example.com/",
            "Example Domain",
            history::How::Typed,
            &here.place,
            cx,
        );
        let query = Query {
            kind: Kind::Browser,
            typed: "exa",
            autofilled: Some("example.com"),
            here: &here,
            suggested: &[],
        };
        let rows = rows::rows(&query, cx);
        let visits: Vec<&Act> = rows
            .iter()
            .map(|row| &row.act)
            .filter(|act| matches!(act, Act::Visit(_)))
            .collect();
        assert_eq!(
            visits,
            [&Act::Visit("https://example.com/".into())],
            "the autofilled page, once"
        );
    });
}
