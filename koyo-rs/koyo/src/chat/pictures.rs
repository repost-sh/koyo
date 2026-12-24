//! The pictures of a chat as its timeline shows them (`docs/chat.md` 5.3): what a message attached
//! over its words, what an answer shows under its own, and what the tools of a piece of work gave
//! back as small tiles under its line, or whole once a step is opened. A click on one opens it in
//! Koyo's viewer (`view/picture.rs`), where the rest of the chat's are a key away; one held down, or
//! right-clicked, opens a menu of what's done with it (`view/picture_menu.rs`).

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, FocusHandle, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement as _, Pixels, Point, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Task, Window, div, img, px,
};
use koyo_agent::kept::Rendition;
use koyo_agent::model::{Attachment, Item};
use koyo_agent::pictures;

use super::attachments;
use super::host_files::HostFile;
use super::rows::Drawing;
use super::thumbnails::{self, Picture};
use super::timeline::{OpenPicture, Timeline};
use super::view::picture_menu;
use crate::blocking;
use crate::shell::with_menu;

/// How big a picture a message attached shows, and one an answer shows.
const ATTACHED: f32 = 160.;
/// How big a picture a tool gave back shows.
const SMALL: f32 = 72.;
/// How high a picture a step gave back shows once the step is opened.
const WHOLE: f32 = 240.;
/// How many pictures a piece of work shows: past them, the last tile says how many more it has.
const MOST_SMALL: usize = 8;

impl Drawing {
    /// What a message attached, above its words: a picture a fixed size, so the row's height is
    /// known before it's read, and any other file by its name, each read from the host. A
    /// picture opens in Koyo's viewer over the chat, anything else where the person would.
    pub(super) fn attached(&self, key: &str, attachments: &[Attachment]) -> Div {
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap_2()
            .pb_1()
            .children((attachments.iter().enumerate()).map(|(at, attachment)| {
                self.tile(format!("attached-{key}-{at}"), attachment, ATTACHED)
            }))
    }

    /// The pictures `answer` shows or links to, under its words, as big as those a message attached;
    /// none for one that shows none.
    pub(super) fn answer_pictures(&self, answer: &Item) -> Option<Div> {
        let tiles: Vec<_> = (pictures::of(answer).enumerate())
            .map(|(at, picture)| self.tile(format!("shown-{}-{at}", answer.id), picture, ATTACHED))
            .collect();
        (!tiles.is_empty()).then(|| div().flex().flex_wrap().gap_2().pt_1().children(tiles))
    }

    /// `pictures`, which the work that goes by `key` gave back, small, in rows; none for work that
    /// gave none.
    pub(super) fn pictures<'a>(
        &self,
        key: &str,
        pictures: impl Iterator<Item = &'a Attachment>,
    ) -> Option<Div> {
        let pictures: Vec<_> = pictures.collect();
        let shown = if pictures.len() > MOST_SMALL {
            MOST_SMALL - 1
        } else {
            pictures.len()
        };
        let tiles = (pictures.iter().take(shown).enumerate())
            .map(|(at, picture)| self.tile(format!("picture-{key}-{at}"), picture, SMALL));
        let more = (pictures.get(shown)).map(|next| self.more(key, next, pictures.len() - shown));
        let drawn = div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .children(tiles)
            .children(more);
        (!pictures.is_empty()).then_some(drawn)
    }

    /// A file of the host's as a tile, a picture `side` wide, which a click opens.
    fn tile(&self, id: String, attachment: &Attachment, side: f32) -> impl IntoElement + use<> {
        let file = (self.files.as_ref()).map(|files| files.file(&attachment.file));
        let read = file.clone().map(Picture::OnHost);
        let tile = attachments::tile(
            SharedString::from(id),
            attachment,
            read,
            &self.thumbnails,
            side,
            self.p,
        );
        let picture = attachment.is_picture().then(|| attachment.clone());
        let offered = picture.clone();
        let tile = match file {
            Some(file) => tile.on_click(self.on_timeline(move |timeline, _, cx| match &picture {
                Some(_) if timeline.holding.took() => {}
                Some(picture) => cx.emit(OpenPicture(picture.file.clone())),
                None => timeline.open_elsewhere(file.clone(), cx),
            })),
            None => tile,
        };
        let named = attachment.name.clone();
        div()
            .debug_selector(move || format!("chat-picture-tile-{named}"))
            .map(|tile| match offered {
                Some(picture) => self.menus(tile, picture),
                None => tile,
            })
            .child(tile)
    }

    /// `shown`, `picture`, with its menu where it's held down or right-clicked.
    fn menus(&self, shown: Div, picture: Attachment) -> Div {
        let held = picture.clone();
        let holds = self.on_timeline(move |timeline, window, cx| {
            timeline.hold(held.clone(), window, cx);
        });
        let shown = shown
            .capture_any_mouse_down(move |event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left {
                    holds(event, window, cx);
                }
            })
            .capture_any_mouse_up(self.on_timeline(|timeline, _, _| timeline.holding.let_go()));
        offers(shown, picture, self.composer.clone())
    }

    /// `pictures`, which the opened step of work that goes by `key` gave back, each whole, one under
    /// the other; a click on one opens it as one on a tile does. None for one that gave none.
    pub(super) fn whole<'a>(
        &self,
        key: &str,
        pictures: impl Iterator<Item = &'a Attachment>,
    ) -> Option<Div> {
        let shown = pictures.enumerate().map(|(at, picture)| {
            let read = self
                .files
                .as_ref()
                .map(|files| Picture::OnHost(files.file(&picture.file)));
            let opens = picture.file.clone();
            let named = picture.name.clone();
            let image = read.map(|read| {
                img(thumbnails::whole(&self.thumbnails, read, WHOLE))
                    .h_full()
                    .max_w_full()
                    .object_fit(ObjectFit::Contain)
            });
            let shown = div()
                .id(SharedString::from(format!("whole-{key}-{at}")))
                .debug_selector(move || format!("chat-picture-whole-{named}"))
                .h(px(WHOLE))
                .min_w(px(SMALL))
                .max_w_full()
                .rounded(px(8.))
                .overflow_hidden()
                .bg(self.p.text.opacity(0.08))
                .cursor_pointer()
                .children(image)
                .on_click(self.on_timeline(move |timeline, _, cx| {
                    if !timeline.holding.took() {
                        cx.emit(OpenPicture(opens.clone()));
                    }
                }));
            self.menus(div(), picture.clone()).max_w_full().child(shown)
        });
        let shown: Vec<_> = shown.collect();
        let column = div().flex().flex_col().items_start().gap(px(6.));
        (!shown.is_empty()).then(|| column.children(shown))
    }

    /// The tile that says `count` more pictures than show, which opens on the first, `next`.
    fn more(&self, key: &str, next: &Attachment, count: usize) -> impl IntoElement + use<> {
        let p = self.p;
        let next = next.file.clone();
        crate::button::bare(SharedString::from(format!("pictures-more-{key}")))
            .size(px(SMALL))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .bg(p.text.opacity(0.08))
            .text_sm()
            .text_color(p.muted)
            .cursor_pointer()
            .hover(move |tile| tile.text_color(p.text))
            .child(format!("+{count}"))
            .on_click(self.on_timeline(move |_, _, cx| cx.emit(OpenPicture(next.clone()))))
    }
}

/// Opens the menu of `picture` at `at`, the chat's `keys` hearing what's chosen from it.
fn offer(
    picture: &Attachment,
    at: Point<Pixels>,
    keys: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    window.focus(keys, cx);
    picture_menu::menu(picture, at).show(at, window, cx);
}

/// `tile` with the menu of `picture` where it's right-clicked, `keys` hearing what's chosen.
pub(super) fn offers(tile: Div, picture: Attachment, keys: FocusHandle) -> Div {
    with_menu(tile, move |window, cx| {
        window.focus(&keys, cx);
        picture_menu::menu(&picture, window.mouse_position())
    })
}

/// How long a picture's held down, with the left button, until it opens its menu.
const HOLDS: Duration = Duration::from_millis(400);

/// A picture held down: until when, and whether it was long enough for its menu, which the click
/// that ends it isn't one for.
#[derive(Default)]
pub(super) struct Holding {
    until: Option<Task<()>>,
    took: bool,
}

impl Holding {
    fn let_go(&mut self) {
        self.until = None;
    }

    #[cfg(test)]
    pub(super) fn is_held(&self) -> bool {
        self.took
    }

    /// Whether the picture just let go was held for its menu, asked once.
    fn took(&mut self) -> bool {
        std::mem::take(&mut self.took)
    }
}

impl Timeline {
    /// A person presses `picture`: held long enough, it opens its menu, where it's pressed.
    fn hold(&mut self, picture: Attachment, window: &mut Window, cx: &mut Context<Self>) {
        self.holding = Holding {
            took: false,
            until: Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(HOLDS).await;
                this.update_in(cx, |this, window, cx| {
                    this.holding.took = true;
                    let at = window.mouse_position();
                    offer(&picture, at, &this.composer, window, cx);
                })
                .ok();
            })),
        };
    }

    /// A person clicked a file a message attached that's no picture: it's read from the host, then
    /// opens where the person would open it.
    fn open_elsewhere(&mut self, file: HostFile, cx: &mut Context<Self>) {
        let here = blocking::spawn(cx.background_executor(), move |may| {
            file.here(Rendition::Whole, may)
        });
        cx.spawn(async move |_, cx| match here.await {
            Ok(path) => cx.update(|cx| cx.open_with_system(&path)),
            Err(error) => log::warn!("a file a message attached couldn't be read: {error}"),
        })
        .detach();
    }
}
