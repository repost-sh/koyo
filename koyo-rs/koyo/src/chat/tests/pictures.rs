//! The chat's pictures in Koyo's viewer over it: opened from the timeline, read from the host once,
//! and gone through with the arrow keys and the buttons at its sides, those the chat doesn't hold
//! too; and all together in its library.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, Focusable as _, ScrollStrategy, TestAppContext,
    TouchPhase,
};
use koyo_agent::ids::ItemId;
use koyo_agent::model::{Attachment, ItemBody, ToolFamily};
use koyo_agent::timeline::RowId;
use serde_json::json;

use super::super::ChatsEvent;
use super::super::timeline::OpenPicture;
use super::super::view::ChatView;
use super::drawing::{settled_with, shell_with_chat, shows, tool};
use super::stand_in::{Reply, StandIn, until};
use crate::test_support::{center_of, click, draw, fingers_over, frames, pressed, scratch};

mod message;

fn png(name: &str) -> Attachment {
    Attachment::new(name, name, "image/png")
}

/// The work of a tool that gave `names` back.
fn gave(names: &[&str]) -> ItemBody {
    let mut body = tool(ToolFamily::Read, "shots", None);
    if let ItemBody::Tool(tool) = &mut body {
        tool.images = names.iter().map(|name| png(name)).collect();
    }
    body
}

/// A chat whose message attached `1.png` and whose work gave `2.png` and `3.png` back, on a host
/// that has them, and `earlier`, of runs further back than the chat holds.
fn with_pictures(
    name: &str,
    earlier: &[&str],
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<ChatView>, StandIn) {
    with_pictures_unless(name, earlier, &Arc::default(), cx)
}

/// The same, on a host that reads no picture small while it's `away`.
fn with_pictures_unless(
    name: &str,
    earlier: &[&str],
    away: &Arc<AtomicBool>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<ChatView>, StandIn) {
    let away = Arc::clone(away);
    let mut shown = settled_with("0001", vec![("p", gave(&["2.png", "3.png"]))]);
    if let ItemBody::UserMessage(message) = &mut shown.items[0].body {
        message.attachments = vec![png("1.png")];
    }
    let every = [earlier, &["1.png", "2.png", "3.png"]].concat();
    let every: Vec<_> = every.into_iter().map(png).collect();
    let mut bytes = std::io::Cursor::new(Vec::new());
    (image::DynamicImage::ImageRgb8(image::RgbImage::new(8, 8)))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let data = STANDARD.encode(bytes.into_inner());
    let host = StandIn::start(&format!("{name}-host"), move |call| match call.method {
        "ReadAttachment" => Reply::of(json!({ "data": data, "end": true })),
        "ReadThumbnails" if away.load(Ordering::Relaxed) => Reply::refused("it's away"),
        "ReadThumbnails" => {
            let files = call.params["files"].as_array().unwrap();
            let read = files
                .iter()
                .map(|file| (file.as_str().unwrap().to_owned(), json!(data)));
            Reply::of(json!(read.collect::<serde_json::Map<_, _>>()))
        }
        "ListThreadPictures" => Reply::of(json!(every)),
        _ => Reply::of(json!({})),
    });
    let (window, _, view, _) = shell_with_chat(name, shown, cx);
    let chats = view.read_with(cx, |view, _| view.chats.clone());
    chats.update(cx, |chats, cx| {
        chats.use_over(host.connecting(), cx);
        chats.read_files_into(&scratch(&format!("{name}-read")));
    });
    draw(window, cx);
    (window, view, host)
}

/// Waits for the picture `file` to show in its viewer.
fn opened(view: &Entity<ChatView>, file: &str, window: AnyWindowHandle, cx: &mut TestAppContext) {
    until(cx, file, |cx| {
        view.read_with(cx, |view, cx| {
            let viewer = view.picture.as_ref().and_then(|open| open.viewer());
            viewer.is_some_and(|viewer| viewer.read(cx).path().ends_with(file))
        })
    });
    draw(window, cx);
}

fn click_picture(view: &Entity<ChatView>, file: &str, cx: &mut TestAppContext) {
    let timeline = view.read_with(cx, |view, _| view.showing().unwrap().timeline.clone());
    timeline.update(cx, |_, cx| cx.emit(OpenPicture(file.into())));
}

#[gpui_kit::test]
fn the_arrow_keys_go_through_every_picture_of_the_chat_and_escape_closes(cx: &mut TestAppContext) {
    let (window, view, host) = with_pictures("chat-pictures-keys", &["0.png"], cx);
    click_picture(&view, "2.png", cx);
    opened(&view, "2.png", window, cx);

    pressed(window, "right", cx);
    opened(&view, "3.png", window, cx);
    pressed(window, "right", cx);
    opened(&view, "3.png", window, cx);
    for before in ["2.png", "1.png", "0.png"] {
        pressed(window, "left", cx);
        opened(&view, before, window, cx);
    }
    let read = host.of("ReadAttachment").len();
    assert_eq!(read, 4, "a picture gone back to isn't read again");

    cx.simulate_keystrokes(window, "escape");
    draw(window, cx);
    assert!(!shows("chat-picture", window, cx));
    let composer = cx.update_window(window, |_, window, cx| {
        let composer = view.read(cx).composer.read(cx);
        composer.focus_handle(cx).is_focused(window)
    });
    assert!(composer.unwrap(), "the keys are back with the composer");
}

#[gpui_kit::test]
fn the_library_shows_every_picture_and_the_one_opened_closes_back_into_it(cx: &mut TestAppContext) {
    let (window, view, host) = with_pictures("chat-pictures-library", &["0.png"], cx);
    click(window, "chat-media-toggle", cx);
    until(cx, "every picture", |cx| {
        view.read_with(cx, |view, _| view.pictures().len() == 4)
    });
    draw(window, cx);
    draw(window, cx);
    assert!(shows("chat-media-3", window, cx), "each has a tile");
    let beside = |what: &str, cx: &mut TestAppContext| center_of(window, what, cx).x;
    assert!(
        beside("chat-media-toggle", cx) > beside("chat-details-toggle", cx),
        "its button is after the card's"
    );
    until(cx, "the thumbnails", |_| {
        !host.of("ReadThumbnails").is_empty()
    });
    let mut asked: Vec<_> = (host.of("ReadThumbnails").iter())
        .flat_map(|params| params["files"].as_array().unwrap().clone())
        .collect();
    assert!(
        host.of("ReadThumbnails").len() <= 2,
        "the chat's together, and the library's"
    );
    asked.sort_by_key(ToString::to_string);
    asked.dedup();
    assert_eq!(asked.len(), 4);

    click(window, "chat-media-0", cx);
    opened(&view, "0.png", window, cx);
    pressed(window, "right", cx);
    opened(&view, "1.png", window, cx);
    cx.simulate_keystrokes(window, "escape");
    draw(window, cx);
    assert!(!shows("chat-picture", window, cx) && shows("chat-media", window, cx));
    cx.simulate_keystrokes(window, "escape");
    draw(window, cx);
    assert!(!shows("chat-media", window, cx));
}

#[gpui_kit::test]
fn the_library_lets_go_of_the_pictures_scrolled_far_past_and_of_all_as_it_closes(
    cx: &mut TestAppContext,
) {
    let earlier: Vec<_> = (0..600).map(|at| format!("before-{at}.png")).collect();
    let earlier: Vec<_> = earlier.iter().map(String::as_str).collect();
    let (window, view, _host) = with_pictures("chat-pictures-many", &earlier, cx);
    click(window, "chat-media-toggle", cx);
    until(cx, "every picture", |cx| {
        view.read_with(cx, |view, _| view.pictures().len() == 603)
    });
    let held = |cx: &mut TestAppContext| {
        view.read_with(cx, |view, cx| {
            let library = view.library.as_ref().unwrap();
            library.thumbnails.read(cx).len()
        })
    };
    draw(window, cx);
    draw(window, cx);
    let screen = held(cx);
    for row in 0..100 {
        view.update(cx, |view, cx| {
            let library = view.library.as_ref().unwrap();
            library.scroll.scroll_to_item(row, ScrollStrategy::Top);
            cx.notify();
        });
        draw(window, cx);
    }
    assert!(held(cx) <= 6 * screen, "{} of {screen} in sight", held(cx));

    let thumbnails = view.read_with(cx, |view, _| {
        view.library.as_ref().unwrap().thumbnails.downgrade()
    });
    cx.simulate_keystrokes(window, "escape");
    draw(window, cx);
    assert!(
        thumbnails.upgrade().is_none(),
        "none is kept once it's closed"
    );
}

#[gpui_kit::test]
fn a_click_on_the_open_picture_leaves_it_alone_and_another_brings_the_rest_back(
    cx: &mut TestAppContext,
) {
    let (window, view, _host) = with_pictures("chat-pictures-alone", &[], cx);
    click_picture(&view, "2.png", cx);
    opened(&view, "2.png", window, cx);
    until(cx, "the picture drawn", |cx| {
        draw(window, cx);
        view.read_with(cx, |view, cx| {
            let viewer = view.picture.as_ref().and_then(|open| open.viewer());
            viewer.is_some_and(|viewer| viewer.read(cx).is_drawn())
        })
    });
    for over in [false, true] {
        click(window, "chat-picture", cx);
        assert_eq!(shows("chat-picture-close", window, cx), over);
        assert_eq!(shows("chat-picture-strip", window, cx), over);
    }
}

#[gpui_kit::test]
fn an_opened_step_shows_its_picture_whole_and_a_click_on_it_opens_it(cx: &mut TestAppContext) {
    let (window, view, _host) = with_pictures("chat-pictures-step", &[], cx);
    assert!(
        shows("chat-picture-tile-2.png", window, cx),
        "small until it's opened"
    );
    let timeline = view.read_with(cx, |view, _| view.showing().unwrap().timeline.clone());
    timeline.update(cx, |timeline, cx| {
        let work = RowId::Work(ItemId("t".into()));
        let row = timeline.rows.iter().position(|row| row.id == work).unwrap();
        timeline.toggle(work, row, cx);
        timeline.toggle(RowId::Item(ItemId("p".into())), row, cx);
    });
    draw(window, cx);
    until(cx, "the picture drawn whole", |cx| {
        draw(window, cx);
        shows("chat-picture-whole-2.png", window, cx)
    });
    assert!(!shows("chat-picture-tile-2.png", window, cx));
    click(window, "chat-picture-whole-2.png", cx);
    opened(&view, "2.png", window, cx);
}

#[gpui_kit::test]
fn the_pictures_go_with_two_fingers_and_let_go_glide_to_the_nearest(cx: &mut TestAppContext) {
    let (window, view, _host) = with_pictures("chat-pictures-swipe", &[], cx);
    click_picture(&view, "2.png", cx);
    opened(&view, "2.png", window, cx);
    until(cx, "those beside it drawn", |cx| {
        draw(window, cx);
        shows("chat-picture-page-3.png", window, cx)
    });
    let middle = |file: &str, cx: &mut TestAppContext| {
        center_of(window, format!("chat-picture-page-{file}"), cx)
            .x
            .as_f32()
    };
    let rest = middle("2.png", cx);
    let beside = middle("3.png", cx) - rest;
    let fingers = |by: f32, phase: TouchPhase, cx: &mut TestAppContext| {
        fingers_over(window, "chat-picture", phase, by, cx);
    };

    fingers(0., TouchPhase::Started, cx);
    fingers(-60., TouchPhase::Moved, cx);
    assert!(
        (middle("2.png", cx) - (rest - 60.)).abs() < 1.,
        "one to one with the fingers"
    );
    assert!(
        (middle("3.png", cx) - middle("2.png", cx) - beside).abs() < 1.,
        "with the next"
    );
    let still = Instant::now() + Duration::from_millis(80);
    while Instant::now() < still {
        std::thread::park_timeout(Duration::from_millis(10));
    }
    fingers(0., TouchPhase::Ended, cx);
    frames(window, 120, cx);
    opened(&view, "2.png", window, cx);
    assert!(
        (middle("2.png", cx) - rest).abs() < 1.,
        "a short pull goes back"
    );

    fingers(0., TouchPhase::Started, cx);
    fingers(-beside * 0.6, TouchPhase::Moved, cx);
    let let_go = middle("3.png", cx);
    fingers(0., TouchPhase::Ended, cx);
    opened(&view, "3.png", window, cx);
    assert!(
        middle("3.png", cx) <= let_go + 1.,
        "it goes on from where it was let go"
    );
    frames(window, 120, cx);
    assert!((middle("3.png", cx) - rest).abs() < 1.);

    fingers(0., TouchPhase::Started, cx);
    fingers(-300., TouchPhase::Moved, cx);
    assert!(
        rest - middle("3.png", cx) < 250.,
        "past the last it gives as a rubber band"
    );
    fingers(0., TouchPhase::Ended, cx);
    frames(window, 120, cx);
    opened(&view, "3.png", window, cx);
}

#[gpui_kit::test]
fn the_buttons_at_its_sides_go_to_the_pictures_beside_it(cx: &mut TestAppContext) {
    let (window, view, _host) = with_pictures("chat-pictures-buttons", &["0.png"], cx);
    click_picture(&view, "2.png", cx);
    opened(&view, "2.png", window, cx);
    let over = center_of(window, "chat-picture", cx).y;
    assert_eq!(
        center_of(window, "chat-picture-next", cx).y,
        over,
        "halfway up its side"
    );
    for (button, file) in [
        ("chat-picture-next", "3.png"),
        ("chat-picture-previous", "2.png"),
    ] {
        click(window, button, cx);
        opened(&view, file, window, cx);
    }
}

#[gpui_kit::test]
fn the_pictures_that_couldnt_be_read_are_asked_for_again_once_the_host_is_reached(
    cx: &mut TestAppContext,
) {
    let away = Arc::new(AtomicBool::new(true));
    let (window, view, host) = with_pictures_unless("chat-pictures-away", &[], &away, cx);
    click(window, "chat-media-toggle", cx);
    let asked = |cx: &mut TestAppContext| {
        draw(window, cx);
        host.of("ReadThumbnails").len()
    };
    until(cx, "all the small copies asked for", |cx| {
        view.read_with(cx, |view, _| view.pictures().len() == 3) && asked(cx) > 0
    });
    let asked_away = asked(cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    assert_eq!(asked(cx), asked_away, "not over and over while it's away");

    away.store(false, Ordering::Relaxed);
    let chats = view.read_with(cx, |view, _| view.chats.clone());
    until(cx, "them asked for again", |cx| {
        chats.update(cx, |_, cx| cx.emit(ChatsEvent::Reached));
        cx.run_until_parked();
        asked(cx) > asked_away
    });
}

#[gpui_kit::test]
fn a_picture_an_answer_shows_is_among_the_chats(cx: &mut TestAppContext) {
    let mut shown = settled_with("0001", vec![("p", gave(&["1.png"]))]);
    for item in &mut shown.items {
        if let ItemBody::AssistantText(answer) = &mut item.body {
            answer.images = vec![png("2.png")];
        }
    }
    let (window, _, view, _) = shell_with_chat("chat-pictures-answer", shown, cx);
    draw(window, cx);
    click(window, "chat-media-toggle", cx);
    let files = view.read_with(cx, |view, _| view.pictures());
    assert_eq!(*files, ["1.png", "2.png"].map(png));
}
