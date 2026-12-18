//! Viewers in the workspace's tabs: a picture opens as a picture in a tab of its own, the
//! pointer zooms it about itself, a drawing's text opens in the Editor on asking, a file
//! written again is shown again, a link to a file opens it, and a moving picture moves while
//! it's seen.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    Action as _, AnyWindowHandle, AppContext as _, Entity, Focusable as _, Modifiers, PinchEvent,
    ScrollDelta,
    ScrollEvent, TestAppContext, TouchPhase, VisualTestContext, point, px,
};
use image::codecs::gif::GifEncoder;
use image::{Delay, Frame, Rgba, RgbaImage};

use super::view::{State, Viewer};
use crate::budget::built_for;
use crate::chat::links::OpenLinked;
use crate::editor::{At, Place, Show};
use crate::files::ViewerPane;
use crate::model::PaneKind;
use crate::shell::Shell;
use crate::test_support::{
    draw, on_screen, open_page, repo, select, shell_with, tabs, with_shell,
};

/// A picture `width` by `height` at `path` under `root`, grey with a see-through corner.
fn picture(root: &Path, path: &str, width: u32, height: u32) {
    let picture = RgbaImage::from_fn(width, height, |x, y| {
        if x < 4 && y < 4 {
            Rgba([0, 0, 0, 0])
        } else {
            Rgba([128, 128, 128, 255])
        }
    });
    picture.save(root.join(path)).unwrap();
}

/// The viewer's pane the shown tab shows.
fn shown_file(shell: &Entity<Shell>, cx: &TestAppContext) -> Entity<ViewerPane> {
    cx.read(|cx| {
        let shell = shell.read(cx);
        let tab = shell.shared.read(cx).workspace.tab_shown(shell.win)?;
        tab.current().viewer().cloned()
    })
    .expect("a viewer's pane shown")
}

fn shown_viewer(shell: &Entity<Shell>, cx: &TestAppContext) -> Entity<Viewer> {
    let file = shown_file(shell, cx);
    cx.read(|cx| file.read(cx).viewer().clone())
}

/// A shell over the checkout at `root`, selected.
fn shell_over(
    root: &Path,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>) {
    let (window, shell) = shell_with(&[root], cx);
    select(&shell, root, cx);
    (window, shell)
}

/// Runs what's pending, drawing `window` each time, until `done` says so: a viewer's thread
/// reads and draws on its own, outside the test's executor.
fn until(window: AnyWindowHandle, cx: &mut TestAppContext, done: impl Fn(&TestAppContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        (cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))).unwrap();
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        assert!(Instant::now() < deadline, "gave up waiting");
        #[expect(
            clippy::disallowed_methods,
            reason = "the viewer's thread isn't the test's to wait on"
        )]
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn open(path: &str, window: AnyWindowHandle, shell: &Entity<Shell>, cx: &mut TestAppContext) {
    with_shell(window, shell, cx, |shell, window, cx| {
        shell.open_file(Place::file(path), true, window, cx);
    });
}

fn zoom(viewer: &Entity<Viewer>, cx: &TestAppContext) -> (f32, bool) {
    cx.read(|cx| {
        let camera = viewer.read(cx).camera;
        (camera.zoom, camera.fit)
    })
}

#[gpui_kit::test]
fn a_picture_opens_as_a_picture_and_the_pointer_zooms_it_about_itself(cx: &mut TestAppContext) {
    let root = repo("viewer-tab-picture", &[]);
    picture(&root, "shot.png", 300, 200);
    let (window, shell) = shell_over(&root, cx);
    open("shot.png", window, &shell, cx);
    let viewer = shown_viewer(&shell, cx);
    until(window, cx, |cx| cx.read(|cx| viewer.read(cx).is_drawn()));
    assert_eq!(tabs(&shell, cx), ["[shot.png]"], "in a tab of its own");
    assert!(cx.read(|cx| matches!(viewer.read(cx).state, State::Open)));
    assert_eq!(zoom(&viewer, cx), (1., true));
    let focused = cx
        .update_window(window, |_, window, cx| {
            viewer.read(cx).focus_handle(cx).contains_focused(window, cx)
        })
        .unwrap();
    assert!(focused, "the viewer has the keyboard");

    let mut visual = VisualTestContext::from_window(window, cx);
    let pages = visual
        .debug_bounds("viewer-pages")
        .expect("the pages on screen");
    let middle = pages.center();
    visual.simulate_event(ScrollEvent {
        position: middle,
        delta: ScrollDelta::Pixels(point(px(0.), px(200.))),
        modifiers: Modifiers::command(),
        ..ScrollEvent::default()
    });
    let (zoomed, fit) = zoom(&viewer, cx);
    assert!((zoomed - 2.).abs() < 0.01, "zoomed to {zoomed}");
    assert!(!fit, "zoomed, it no longer follows the pane");
    visual.simulate_event(PinchEvent {
        position: middle,
        delta: -0.5,
        modifiers: Modifiers::none(),
        phase: TouchPhase::Moved,
    });
    let (pinched, _) = zoom(&viewer, cx);
    assert!((pinched - 1.).abs() < 0.01, "pinched to {pinched}");
    visual.simulate_event(ScrollEvent {
        position: middle,
        delta: ScrollDelta::Pixels(point(px(0.), px(600.))),
        modifiers: Modifiers::command(),
        ..ScrollEvent::default()
    });
    let (big, _) = zoom(&viewer, cx);
    assert!((big - 8.).abs() < 0.05, "zoomed to {big}");
    let scroll = |cx: &TestAppContext| cx.read(|cx| viewer.read(cx).camera.scroll);
    let before = scroll(cx);
    visual.simulate_event(ScrollEvent {
        position: middle,
        delta: ScrollDelta::Pixels(point(px(-30.), px(-40.))),
        ..ScrollEvent::default()
    });
    let after = scroll(cx);
    assert!(
        (zoom(&viewer, cx).0 - big).abs() < 0.001,
        "the wheel alone doesn't zoom"
    );
    assert_eq!(
        (after.0 - before.0, after.1 - before.1),
        (30., 40.),
        "it moves by the wheel's deltas"
    );
    visual.simulate_keystrokes("cmd-=");
    assert!(zoom(&viewer, cx).0 > 1.01, "⌘= zooms in");
    visual.simulate_keystrokes("cmd-0");
    assert_eq!(zoom(&viewer, cx), (1., true), "⌘0 fits it again");
    let _ = std::fs::remove_dir_all(&root);
}

/// A drawing's Source, over it, opens its text in the checkout's Editor, which takes the
/// keyboard; the drawing's tab stays.
#[gpui_kit::test]
fn a_drawings_source_opens_its_text_in_the_editor(cx: &mut TestAppContext) {
    let root = repo("viewer-tab-drawing", &[]);
    std::fs::write(
        root.join("logo.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32"><rect width="64" height="32"/></svg>"#,
    )
    .unwrap();
    let (window, shell) = shell_over(&root, cx);
    open("logo.svg", window, &shell, cx);
    let viewer = shown_viewer(&shell, cx);
    until(window, cx, |cx| cx.read(|cx| viewer.read(cx).is_drawn()));
    let mut visual = VisualTestContext::from_window(window, cx);
    let source = visual.debug_bounds("show-text").expect("the drawing's Source");
    visual.simulate_click(source.center(), Modifiers::none());
    visual.run_until_parked();
    let editor = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let (at, _) = workspace.find_pane(|pane| pane.kind() == PaneKind::Editor)?;
        let tab = workspace.tab(at)?;
        tab.panes()
            .into_iter()
            .find_map(|pane| pane.editor().cloned())
    });
    let editor = editor.expect("the checkout's Editor");
    let asked = cx.read(|cx| editor.read(cx).asked().to_vec());
    assert_eq!(asked, [Show::File(Place::file(root.join("logo.svg")))]);
    assert_eq!(tabs(&shell, cx), ["logo.svg", "[Editor]"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui_kit::test]
fn a_picture_written_again_is_shown_again(cx: &mut TestAppContext) {
    let root = repo("viewer-tab-reread", &[]);
    picture(&root, "shot.png", 300, 200);
    let (window, shell) = shell_over(&root, cx);
    open("shot.png", window, &shell, cx);
    let viewer = shown_viewer(&shell, cx);
    until(window, cx, |cx| cx.read(|cx| viewer.read(cx).is_drawn()));
    picture(&root, "shot.png", 120, 60);
    viewer.update(cx, Viewer::reread);
    let size = |cx: &TestAppContext| {
        cx.read(|cx| viewer.read(cx).probe.as_ref().map(|probe| probe.pixels))
    };
    until(window, cx, |cx| size(cx) == Some((120, 60)));
    until(window, cx, |cx| {
        cx.read(|cx| {
            (viewer.read(cx).picture.as_ref()).is_some_and(|picture| picture.size(0).width.0 == 120)
        })
    });
    let _ = std::fs::remove_dir_all(&root);
}

/// A link to a file opens it: text in the checkout's Editor, at the line and column the link
/// names, and a picture in a tab of its own, in the checkout or outside it.
#[gpui_kit::test]
fn a_link_to_a_file_opens_it_in_the_editor_or_a_tab_of_its_own(cx: &mut TestAppContext) {
    let root = repo("viewer-tab-link", &[("src/lib.rs", "pub fn a() {}\npub fn b() {}\n")]);
    picture(&root, "shot.png", 30, 20);
    let (window, shell) = shell_over(&root, cx);
    let open = |path: &Path, at: Option<At>, cx: &mut TestAppContext| {
        let path = path.to_path_buf();
        (cx.update_window(window, |_, window, cx| {
            window.dispatch_action(OpenLinked { path, at }.boxed_clone(), cx);
        }))
        .unwrap();
        cx.run_until_parked();
        tabs(&shell, cx)
    };
    let line = At {
        line: 2,
        column: Some(5),
    };
    assert_eq!(open(&root.join("src/lib.rs"), Some(line), cx), ["[Editor]"]);
    let asked = cx.read(|cx| {
        let shell = shell.read(cx);
        let tab = shell.shared.read(cx).workspace.tab_shown(shell.win)?;
        Some(tab.current().editor()?.read(cx).asked().to_vec())
    });
    let place = Place {
        path: root.join("src/lib.rs"),
        at: Some(line),
    };
    assert_eq!(asked, Some(vec![Show::File(place)]));
    assert_eq!(open(&root.join("shot.png"), None, cx), ["Editor", "[shot.png]"]);
    let elsewhere = crate::test_support::scratch("viewer-tab-link-pasted");
    picture(&elsewhere, "koyo-paste-1.png", 30, 20);
    assert_eq!(
        open(&elsewhere.join("koyo-paste-1.png"), None, cx),
        ["Editor", "shot.png", "[koyo-paste-1.png]"]
    );
    let viewer = shown_viewer(&shell, cx);
    until(window, cx, |cx| cx.read(|cx| viewer.read(cx).is_drawn()));
    assert_eq!(
        open(&root.join("shot.png"), None, cx),
        ["Editor", "[shot.png]", "koyo-paste-1.png"],
        "a picture open already is shown where it is"
    );
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&elsewhere);
}

/// A moving picture at `path` of three frames, each shown for a tenth of a second.
fn moving(path: &Path) {
    let file = std::fs::File::create(path).unwrap();
    let frames = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]].map(|colour| {
        let tenth = Delay::from_saturating_duration(Duration::from_millis(100));
        Frame::from_parts(RgbaImage::from_pixel(32, 16, Rgba(colour)), 0, 0, tenth)
    });
    GifEncoder::new(file).encode_frames(frames).unwrap();
}

/// A moving picture moves on at each frame's time while it's drawn; in a window nobody sees, or
/// a tab not shown, nothing wakes for its frames, and seen again it moves on.
#[gpui_kit::test]
fn a_moving_picture_moves_only_while_it_is_seen(cx: &mut TestAppContext) {
    let root = repo("viewer-tab-moving", &[]);
    moving(&root.join("moving.gif"));
    let (window, shell) = shell_over(&root, cx);
    open("moving.gif", window, &shell, cx);
    let viewer = shown_viewer(&shell, cx);
    let frames = |cx: &TestAppContext| {
        cx.read(|cx| (viewer.read(cx).picture.as_ref()).map(|picture| picture.frame_count()))
    };
    until(window, cx, |cx| frames(cx) == Some(3));
    let pane = shell.read_with(cx, |shell, cx| {
        shell.shared.read(cx).shown_tab_key(shell.win).unwrap()
    });
    let woke = Rc::new(Cell::new(0));
    let counted = Rc::clone(&woke);
    let _woken = cx.update(|cx| cx.observe(&viewer, move |_, _| counted.set(counted.get() + 1)));
    let second = Duration::from_secs(1);
    let woken_in = |time: Duration, cx: &mut TestAppContext| {
        let before = woke.get();
        cx.executor().advance_clock(time);
        cx.run_until_parked();
        woke.get() - before
    };
    assert!(built_for(window, cx, second).frames >= 5, "drawn, it moves on");

    on_screen(window, false, cx);
    assert!(woken_in(2 * second, cx) <= 1, "it woke in a window nobody sees");
    on_screen(window, true, cx);
    assert!(built_for(window, cx, second).frames >= 5, "seen again, it moves on");

    open_page(window, &shell, Some("https://example.com/"), cx);
    draw(window, cx);
    assert!(woken_in(2 * second, cx) <= 1, "it woke with its tab not shown");
    shell.update(cx, |shell, cx| assert!(shell.show_tab_holding(pane, cx)));
    draw(window, cx);
    assert!(built_for(window, cx, second).frames >= 5, "shown again, it moves on");
    let _ = std::fs::remove_dir_all(&root);
}
