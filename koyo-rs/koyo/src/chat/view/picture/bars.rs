//! What's over a picture open in the chat's viewer, as the phone has it (`PictureBars.swift`): on
//! glass, back to the chat and what the picture is called at the top, what shares it and what opens
//! it elsewhere at the foot, and what goes to those beside it at the sides; and between them the
//! chat's others in a strip, the one that shows in the middle and wider than the rest.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, Context, Div, ElementId, InteractiveElement as _,
    IntoElement as _, ObjectFit, ParentElement as _, ScrollEvent,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, ease_out_quint,
    img, px, relative, white,
};
use koyo_agent::words::kept_on;

use super::{Album, ClosePicture, NextPicture, Opened, Place, PreviousPicture};
use crate::chat::thumbnails::filling_square;
use crate::chat::view::ChatView;
use crate::cut::Cut as _;
use crate::native::share::{Shared, Side, share};
use crate::shell::glass::{self, Act, Face, Part};
use crate::symbol::{Weight, symbol};

/// How big a round button is, the room round what's over the picture, and how wide what it's called
/// gets.
const BUTTON: f32 = 36.;
const ROUND: f32 = 14.;
const TITLE: f32 = 360.;
/// How high the strip is, how wide each of its pictures but the one that shows, the room between
/// two, and the room the one that shows takes to each side of a narrow one's.
const STRIP: f32 = 44.;
const NARROW: f32 = 30.;
const STEP: f32 = NARROW + 3.;
const ASIDE: f32 = (STRIP - NARROW) / 2. + 8.;
/// How many of the strip's pictures are drawn to each side of the one that shows.
const BESIDE: usize = 40;
const SLIDES: Duration = Duration::from_millis(220);

impl ChatView {
    /// What's over the open picture, at `place` in its album.
    pub(super) fn bars(
        &self,
        open: &Opened,
        place: &Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let path = open.path(cx);
        let chat = cx.weak_entity();
        let act = move |does: fn(&mut ChatView, &mut Window, &mut Context<ChatView>)| {
            let chat = chat.clone();
            move |_, window: &mut Window, cx: &mut gpui_kit::App| {
                chat.update(cx, |chat, cx| does(chat, window, cx)).ok();
            }
        };
        let back = Act::on_click(
            "Back",
            act(|chat, window, cx| {
                chat.close_picture(&ClosePicture, window, cx);
            }),
        );
        let before = Act::on_click(
            "Previous Picture",
            act(|chat, window, cx| {
                chat.previous_picture(&PreviousPicture, window, cx);
            }),
        )
        .enabled(place.before().is_some());
        let after = Act::on_click(
            "Next Picture",
            act(|chat, window, cx| {
                chat.next_picture(&NextPicture, window, cx);
            }),
        )
        .enabled(place.after().is_some());
        let mut round = |name, face, act| button(name, face, act, window, cx);
        let back = round("chat-picture-close", "chevron.left", back);
        let sides = (place.all.len() > 1).then(|| {
            [
                side(round("chat-picture-previous", "chevron.left", before)).left(px(ROUND)),
                side(round("chat-picture-next", "chevron.right", after)).right(px(ROUND)),
            ]
        });
        let remove = (open.album == Album::Draft).then(|| {
            let remove = Act::on_click("Remove", act(ChatView::remove_picture));
            round("chat-picture-remove", "trash", remove)
        });
        let does = path.map(|path| {
            let elsewhere = path.clone();
            let share = Act::on_click("Share", move |at, window, cx| {
                share(Shared::File(path.clone()), at, Side::Above, window, cx);
            });
            let opens = Act::on_click("Open in Default App", move |_, _, cx| {
                cx.open_with_system(&elsewhere);
            });
            [
                round("chat-picture-share", "square.and.arrow.up", share),
                round("chat-picture-open", "arrow.up.forward.app", opens),
            ]
        });
        let called = glass::on_black(
            "chat-picture-called",
            STRIP,
            called(place)
                .map(|called| Part::drawn(called).named("chat-picture-called"))
                .into_iter()
                .collect(),
            window,
            cx,
        );
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .top(px(ROUND))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(called),
            )
            .child(div().absolute().top(px(ROUND)).left(px(ROUND)).child(back))
            .children(sides.into_iter().flatten())
            .children((place.all.len() > 1).then(|| self.strip(open, place, cx)))
            .children(does.map(|does| foot(does, remove)))
    }

    /// The album's pictures under the open one: a click on another goes to it, and two fingers moved
    /// across go through them as they pass the middle.
    fn strip(
        &self,
        open: &Opened,
        place: &Place,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        let from = place.at;
        let first = from.saturating_sub(BESIDE);
        let shown = place.all.iter().enumerate().skip(first).take(2 * BESIDE + 1);
        let pictures: Vec<_> = shown
            .map(|(at, picture)| {
                let read = self.picture_from(open.album, &picture.file, cx);
                let drawn = read.map(|read| {
                    img(filling_square(&open.thumbnails, read, STRIP))
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                });
                let wide = if at == place.at { STRIP } else { NARROW };
                let aside = match at.cmp(&place.at) {
                    std::cmp::Ordering::Less => -ASIDE,
                    std::cmp::Ordering::Equal => 0.,
                    std::cmp::Ordering::Greater => ASIDE,
                };
                let middle = (at as f32 - place.at as f32) * STEP + aside;
                let file = picture.file.clone();
                div()
                    .id(("chat-picture-strip", at))
                    .debug_selector(move || format!("chat-picture-strip-{at}"))
                    .absolute()
                    .left(relative(0.5))
                    .ml(px(middle - wide / 2.))
                    .w(px(wide))
                    .h_full()
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(white().opacity(0.1))
                    .cursor_pointer()
                    .children(drawn)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go_to(file.clone(), window, cx);
                        if let Some(open) = &mut this.picture {
                            open.slid_from = Some(from);
                        }
                    }))
            })
            .collect();
        let along = open.glide.offset / open.step().max(1.) * STEP;
        let slid = (place.at as f32 - open.slid_from.unwrap_or(place.at) as f32) * STEP;
        let slides = Animation::new(SLIDES).with_easing(ease_out_quint());
        let track = div()
            .absolute()
            .inset_0()
            .children(pictures)
            .with_animation(
                ElementId::NamedInteger("chat-picture-slides".into(), place.at as u64),
                slides,
                move |track, gone| track.left(px(slid * (1. - gone) + along)),
            );
        div()
            .id("chat-picture-strip")
            .debug_selector(|| "chat-picture-strip".into())
            .absolute()
            .bottom(px(ROUND + BUTTON + 10.))
            .left_0()
            .right_0()
            .h(px(STRIP))
            .overflow_hidden()
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let delta = event.delta.pixel_delta(px(STEP));
                let by = f32::from(delta.x) + f32::from(delta.y);
                this.strip_moved(by, window, cx);
                cx.stop_propagation();
            }))
            .child(track)
    }

    /// The strip was moved by `by`: past each picture's width, the next is gone to.
    fn strip_moved(&mut self, by: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.picture else {
            return;
        };
        open.moved += by;
        if open.moved.abs() < STEP {
            return;
        }
        let on = open.moved < 0.;
        open.moved = 0.;
        if on {
            self.next_picture(&NextPicture, window, cx);
        } else {
            self.previous_picture(&PreviousPicture, window, cx);
        }
    }
}

/// A round button on glass, `name` to a test, showing the system's symbol `shows`.
fn button(
    name: &'static str,
    shows: &'static str,
    act: Act,
    window: &mut Window,
    cx: &mut Context<ChatView>,
) -> AnyElement {
    let face = Face::symbol(&symbol(shows, 15.).weight(Weight::Semibold));
    let part = Part::button(BUTTON, face, act).named(name);
    glass::on_black(name, BUTTON, vec![part], window, cx).into_any_element()
}

/// What's done with the picture, at the foot: what shares it on the left, what opens it elsewhere on
/// the right, with what takes it off the message in the corner, if it's on one.
fn foot([share, opens]: [AnyElement; 2], remove: Option<AnyElement>) -> Div {
    let right = div().flex().gap_2().child(opens).children(remove);
    div()
        .absolute()
        .bottom(px(ROUND))
        .left(px(ROUND))
        .right(px(ROUND))
        .flex()
        .justify_between()
        .child(share)
        .child(right)
}

/// `button` halfway up a side.
fn side(button: AnyElement) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .flex()
        .items_center()
        .child(button)
}

/// What the picture is called, over its file's name, or over when it was kept where the chat calls
/// it no more than that.
fn called(place: &Place) -> Option<Div> {
    let picture = place.picture()?;
    let under = match &picture.title {
        Some(_) => Some(picture.name.clone()),
        None => picture.kept_at.as_ref().and_then(kept_on),
    };
    let called = picture.title.as_ref().unwrap_or(&picture.name).clone();
    let under = under.map(|under| {
        div()
            .max_w(px(TITLE))
            .text_xs()
            .text_color(white().opacity(0.7))
            .cut()
            .child(under)
    });
    let words = div()
        .px_5()
        .flex()
        .flex_col()
        .items_center()
        .text_color(white())
        .child(
            div()
                .max_w(px(TITLE))
                .text_sm()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .cut()
                .child(called),
        )
        .children(under);
    Some(words)
}
