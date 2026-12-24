//! The chat's pictures and the message being written: included in it from their menu, opened from
//! their tiles there and taken off it, there and by the cross on a tile; and that menu, opened once.

use std::time::Duration;

use gpui_kit::{
    AppContext as _, ClipboardItem, Focusable as _, Image, ImageFormat, Modifiers, MouseButton,
    Point, TestAppContext, VisualTestContext, point, px,
};

use super::super::super::attachments::sources_of;
use super::super::super::view::picture_menu::{Does, OnPicture};
use super::super::drawing::shows;
use super::super::stand_in::until;
use super::{opened, png, with_pictures};
use crate::test_support::{center_of, click, draw, drawn, hover, pressed, scratch};

#[gpui_kit::test]
fn a_picture_included_joins_the_message_once_from_the_library_too(cx: &mut TestAppContext) {
    let (window, view, _host) = with_pictures("chat-pictures-include", &[], cx);
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    let folder = scratch("chat-pictures-include-draft");
    composer.update(cx, |composer, _| composer.keep_attached_in(folder));
    let include = OnPicture {
        picture: png("1.png"),
        does: Does::Include,
        at: Point::default(),
    };
    for from_library in [false, true] {
        if from_library {
            click(window, "chat-media-toggle", cx);
        }
        cx.dispatch_action(window, include.clone());
        draw(window, cx);
    }
    let attached = composer.read_with(cx, |composer, _| -> Vec<_> {
        composer.kept_attachments().cloned().collect()
    });
    assert_eq!(attached, [png("1.png")], "it's named as the host has it, not sent up again");
    assert!(
        !shows("chat-media", window, cx),
        "the library makes way for the message"
    );
    let focused = cx.update_window(window, |_, window, cx| {
        composer.read(cx).focus_handle(cx).is_focused(window)
    });
    assert!(focused.unwrap(), "what's said of it is typed at once");
}

#[gpui_kit::test]
fn the_pictures_attached_to_the_message_open_from_their_tiles_and_come_off_it_there(
    cx: &mut TestAppContext,
) {
    let (window, view, _host) = with_pictures("chat-pictures-draft", &[], cx);
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    let folder = scratch("chat-pictures-draft-kept");
    let notes = folder.join("notes.txt");
    std::fs::write(&notes, "hi").unwrap();
    composer.update(cx, |composer, cx| {
        composer.keep_attached_in(folder.join("kept"));
        composer.attach_paths(&[notes], cx);
        for shade in [0, 200] {
            let picture = image::RgbImage::from_pixel(8, 8, image::Rgb([shade; 3]));
            let mut bytes = std::io::Cursor::new(Vec::new());
            (image::DynamicImage::ImageRgb8(picture))
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            let pasted = Image::from_bytes(ImageFormat::Png, bytes.into_inner());
            composer.attach(sources_of(&ClipboardItem::new_image(&pasted)), cx);
        }
    });
    let kept = |cx: &mut TestAppContext| -> Vec<String> {
        composer.read_with(cx, |composer, _| {
            composer.kept_attachments().map(|kept| kept.file.clone()).collect()
        })
    };
    until(cx, "all kept", |cx| kept(cx).len() == 3);
    let files = kept(cx);
    draw(window, cx);

    click(window, "chat-attached-1", cx);
    opened(&view, &files[1], window, cx);
    assert!(shows("chat-picture-strip-1", window, cx));
    assert!(!shows("chat-picture-strip-2", window, cx), "the message's pictures alone");
    pressed(window, "right", cx);
    opened(&view, &files[2], window, cx);

    click(window, "chat-picture-remove", cx);
    opened(&view, &files[1], window, cx);
    assert_eq!(kept(cx), files[..2]);
    click(window, "chat-picture-remove", cx);
    assert!(!shows("chat-picture", window, cx), "with none left, the chat is back");
    assert_eq!(kept(cx), files[..1]);
}

/// The cross in the corner of a tile overlaps its picture.
#[gpui_kit::test]
fn the_cross_on_an_attached_picture_removes_it_and_opens_nothing(cx: &mut TestAppContext) {
    let (window, view, _host) = with_pictures("chat-pictures-cross", &[], cx);
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.include(png("1.png"), cx));
    let tile = drawn(window, "chat-attached-0", cx).unwrap();
    let cross = point(tile.right() - px(8.), tile.top() + px(8.));
    hover(window, cross, cx);
    draw(window, cx);
    VisualTestContext::from_window(window, cx).simulate_click(cross, Modifiers::default());
    draw(window, cx);
    composer.read_with(cx, |composer, _| assert_eq!(composer.kept_attachments().count(), 0));
    assert!(!shows("chat-picture", window, cx), "the click was the cross's alone");
}

/// A right-click opens the picture's menu, which keeps the button's release from the window: it's no
/// picture held down, which would open the menu once more behind the first.
#[gpui_kit::test]
fn a_right_click_on_a_picture_isnt_one_held_down(cx: &mut TestAppContext) {
    let (window, view, _host) = with_pictures("chat-pictures-right", &[], cx);
    let tile = center_of(window, "chat-picture-tile-1.png", cx);
    VisualTestContext::from_window(window, cx).simulate_mouse_down(
        tile,
        MouseButton::Right,
        Modifiers::default(),
    );
    cx.executor().advance_clock(Duration::from_secs(1));
    draw(window, cx);
    let timeline = view.read_with(cx, |view, _| view.showing().unwrap().timeline.clone());
    timeline.read_with(cx, |timeline, _| assert!(!timeline.holding.is_held()));

    VisualTestContext::from_window(window, cx).simulate_mouse_down(
        tile,
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.executor().advance_clock(Duration::from_secs(1));
    draw(window, cx);
    timeline.read_with(cx, |timeline, _| assert!(timeline.holding.is_held()));
}
