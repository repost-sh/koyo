use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use gpui_kit::{AppContext as _, Entity, TestAppContext, px, size};

use super::Editors;
use koyo_daemon::editor::wire::Tell;
use crate::browser::{EditorView, Opened};
use crate::browser::editor::link::Event;
use crate::editor::{At, Place, Show};
use crate::test_support::in_window;

const FOLDER: &str = "/work/app";

/// The Editor of the worktree at [`FOLDER`], in a window, and the app's Editors.
fn editor(cx: &mut TestAppContext) -> (Entity<EditorView>, Entity<Editors>) {
    cx.update(crate::test_support::init);
    let (_, view) = in_window(size(px(800.), px(600.)), cx, |window, cx| {
        cx.new(|cx| EditorView::new(Opened::Here(PathBuf::from(FOLDER)), window, cx))
    });
    (view, cx.update(Editors::global))
}

/// The workbench on `folder` says hello as link `link`: what it's told from then on.
fn link(editors: &Entity<Editors>, link: u64, folder: &str, cx: &mut TestAppContext) -> Receiver<Tell> {
    let (tell, told) = channel();
    let linked = Event::Linked {
        link,
        folder: PathBuf::from(folder),
        tell,
    };
    editors.update(cx, |editors, cx| editors.heard(linked, cx));
    told
}

#[gpui_kit::test]
fn what_an_editor_is_asked_before_its_workbench_links_reaches_it_once_it_does(
    cx: &mut TestAppContext,
) {
    let (view, editors) = editor(cx);
    let place = Place {
        path: PathBuf::from("src/main.rs"),
        at: Some(At {
            line: 3,
            column: Some(7),
        }),
    };
    drop(view.update(cx, |view, cx| view.show(Show::File(place), cx)));
    let told = link(&editors, 1, FOLDER, cx);
    let open = Tell::Open {
        path: "/work/app/src/main.rs".into(),
        line: Some(3),
        column: Some(7),
    };
    assert_eq!(told.try_iter().collect::<Vec<_>>(), [open]);
    drop(view.update(cx, |view, cx| view.show(Show::Changes, cx)));
    assert_eq!(told.try_iter().collect::<Vec<_>>(), [Tell::Changes {}]);
}

#[gpui_kit::test]
fn a_workbench_that_links_again_takes_the_place_of_the_one_that_closed(cx: &mut TestAppContext) {
    let (view, editors) = editor(cx);
    let first = link(&editors, 1, FOLDER, cx);
    editors.update(cx, |editors, cx| editors.heard(Event::Closed { link: 1 }, cx));
    drop(view.update(cx, |view, cx| view.show(Show::Changes, cx)));
    assert!(first.try_recv().is_err(), "a closed link is told nothing");
    let second = link(&editors, 2, FOLDER, cx);
    assert_eq!(second.try_iter().collect::<Vec<_>>(), [Tell::Changes {}]);
}

#[gpui_kit::test]
fn a_workbench_on_a_folder_no_editor_shows_is_let_go(cx: &mut TestAppContext) {
    let (_view, editors) = editor(cx);
    let told = link(&editors, 9, "/work/elsewhere", cx);
    assert!(told.try_recv().is_err(), "nothing holds its link");
}

#[gpui_kit::test]
fn closing_the_last_editor_keeps_the_server_warm_briefly_and_reopening_cancels_the_stop(
    cx: &mut TestAppContext,
) {
    let (view, editors) = editor(cx);
    let id = view.entity_id();
    let starts = cx.read(|cx| editors.read(cx).starts);
    editors.update(cx, |editors, cx| {
        editors.detach(std::path::Path::new(FOLDER), id, cx);
    });
    assert_eq!(cx.read(|cx| editors.read(cx).starts), starts, "not stopped immediately");
    assert!(cx.read(|cx| editors.read(cx).idle_stop.is_some()), "idle stop scheduled");

    editors.update(cx, |editors, cx| {
        editors.attach(std::path::Path::new(FOLDER), id, cx);
    });
    assert!(cx.read(|cx| editors.read(cx).idle_stop.is_none()), "re-attaching cancels the stop");
}
