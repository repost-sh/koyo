//! The chat's pictures all together (`docs/chat.md` 5.3): every one its messages attached, its
//! tools gave back and its answers show, however far back, as the host lists them, small, in a grid
//! over the chat that a click opens in the viewer (`picture.rs`), which goes through the same list.
//! The button in the pane's header opens it; Esc or its × closes it.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement as _, KeyBinding, ParentElement as _, Styled as _, Subscription, Task,
    UniformListScrollHandle, Window, actions, deferred, div, px,
};
use koyo_agent::ids::ThreadId;
use koyo_agent::model::Attachment;
use koyo_agent::pictures;
use koyo_workspace_control::words::checkout::counted;

use super::ChatView;
use super::picture::Album;
use crate::chat::attachments;
use crate::chat::host_files::HostFiles;
use crate::chat::pictures::offers;
use crate::chat::thumbnails::{Picture, Thumbnails};
use crate::list;
use crate::shell::icon_button;
use crate::theme;

actions!(chat, [CloseMedia]);

/// Where the library open over a chat has the keys.
const KEYS: &str = "ChatMedia";
/// How big a picture shows, and the room between two and round them all.
const TILE: f32 = 132.;
const GAP: f32 = 8.;
const ROUND: f32 = 16.;
/// How many screens of them stay drawn above those in sight, and below.
const SCREENS_KEPT: usize = 2;
/// The height of the line over them.
const HEAD: f32 = 44.;

pub(in crate::chat) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseMedia, Some(KEYS))]);
}

/// The chat's pictures, kept up with while something shows them.
#[derive(Default)]
pub(in crate::chat) struct Listed {
    thread: Option<ThreadId>,
    /// Those its host last listed, however far back, and those the thread held as it was asked:
    /// it's asked again once the thread holds others.
    on_host: Vec<Attachment>,
    held: Vec<Attachment>,
    /// All of them, each once.
    every: Rc<[Attachment]>,
    _asking: Option<Task<()>>,
    _following: Option<Subscription>,
}

impl Listed {
    /// Those the host listed, and after them those the thread holds that came since.
    fn gather(&mut self) {
        self.every = pictures::every(&self.on_host, self.held.iter()).into();
    }
}

/// The library open over the chat.
pub(in crate::chat) struct Library {
    focus: FocusHandle,
    pub(in crate::chat) scroll: UniformListScrollHandle,
    pub(in crate::chat) thumbnails: Entity<Thumbnails>,
    /// How many pictures a row has, as wide as the tab last was.
    columns: usize,
}

impl Library {
    /// The rows in sight, as it's scrolled, and those of a few screens above and below.
    fn near(&self) -> Range<usize> {
        let screen = list::page(&self.scroll, TILE + GAP).unsigned_abs() + 1;
        let scrolled = -self.scroll.0.borrow().base_handle.offset().y.as_f32();
        let first = (scrolled / (TILE + GAP)).max(0.) as usize;
        let around = screen * SCREENS_KEPT;
        first.saturating_sub(around)..first + screen + around
    }
}

impl ChatView {
    /// Opens the chat's library over it, with the keys, or closes it.
    pub(in crate::chat) fn toggle_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.is_some() {
            self.close_library(&CloseMedia, window, cx);
            return;
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.library = Some(Library {
            focus,
            scroll: UniformListScrollHandle::new(),
            thumbnails: Thumbnails::new(&self.chats, cx),
            columns: 1,
        });
        self.follow_pictures(cx);
        cx.notify();
    }

    /// Closes the library, the keys back with the message being written.
    pub(super) fn close_library(
        &mut self,
        _: &CloseMedia,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.library = None;
        self.forget_pictures();
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    /// What has the keys in the library, while it's open.
    pub(super) fn library_focus(&self) -> Option<FocusHandle> {
        self.library.as_ref().map(|library| library.focus.clone())
    }

    /// Every picture of the chat, in its timeline's order, while something shows them.
    pub(in crate::chat) fn pictures(&self) -> Rc<[Attachment]> {
        Rc::clone(&self.listed.every)
    }

    /// Has the host list the pictures of the chat on show, unless it did, and again each time the
    /// thread holds more or fewer.
    pub(super) fn follow_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.showing().map(|shown| shown.thread.clone()) else {
            return;
        };
        let id = thread.read(cx).id().clone();
        if self.listed.thread.as_ref() == Some(&id) {
            return;
        }
        self.listed = Listed {
            thread: Some(id),
            _following: Some(cx.observe(&thread, |this, _, cx| this.pictures_changed(cx))),
            ..Listed::default()
        };
        self.list_pictures(cx);
    }

    /// What the host listed goes once nothing shows it.
    pub(super) fn forget_pictures(&mut self) {
        if self.library.is_none() && self.picture.is_none() {
            self.listed = Listed::default();
        }
    }

    /// The pictures the thread on show holds.
    fn held_pictures<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = &'a Attachment> {
        let replica = (self.showing()).and_then(|shown| shown.thread.read(cx).replica());
        replica.into_iter().flat_map(pictures::held)
    }

    /// The thread changed: its pictures are listed again if it holds others.
    fn pictures_changed(&mut self, cx: &mut Context<Self>) {
        if !self.held_pictures(cx).eq(&self.listed.held) {
            self.list_pictures(cx);
        }
    }

    /// Has the host list the pictures of the chat followed, if one is.
    pub(super) fn list_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.listed.thread.clone() else {
            return;
        };
        self.listed.held = self.held_pictures(cx).cloned().collect();
        self.listed.gather();
        let listing = self.chats.read(cx).pictures(id, cx);
        self.listed._asking = Some(cx.spawn(async move |this, cx| {
            let listed = listing.await;
            this.update(cx, |this, cx| match listed {
                Ok(pictures) => {
                    this.listed.on_host = pictures;
                    this.listed.gather();
                    cx.notify();
                }
                Err(error) => log::warn!("a chat's pictures couldn't be listed: {error}"),
            })
            .ok();
        }));
    }

    /// The library over the chat, if it's open, deferred above what floats there.
    pub(super) fn library_over(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let library = self.library.as_ref()?;
        let p = theme::palette(cx);
        let pictures = self.pictures();
        let files = self.chats.read(cx).host_files();
        let says = match pictures.len() {
            0 => "No images yet".to_owned(),
            count => counted(count, "image"),
        };
        let close = icon_button("chat-media-close", IconName::X, "Close", cx)
            .small()
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_library(&CloseMedia, window, cx);
            }));
        let head = div()
            .h(px(HEAD))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .pl(px(ROUND))
            .pr_2()
            .child(div().text_color(p.text).child("Media"))
            .child(div().flex_1().text_xs().text_color(p.muted).child(says))
            .child(close);
        let over = div()
            .id("chat-media")
            .debug_selector(|| "chat-media".into())
            .track_focus(&library.focus)
            .key_context(KEYS)
            .on_action(cx.listener(Self::close_library))
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(p.card)
            .child(head)
            .child(Self::grid(library, files, pictures, cx));
        Some(deferred(over).with_priority(1).into_any_element())
    }

    /// The pictures in rows, of which only those in sight are drawn, and those of the screen after
    /// them made ready; those a few screens away are kept.
    fn grid(
        library: &Library,
        files: Option<HostFiles>,
        pictures: Rc<[Attachment]>,
        cx: &mut Context<Self>,
    ) -> Div {
        let columns = library.columns;
        let count = pictures.len().div_ceil(columns);
        let (thumbnails, keys) = (library.thumbnails.clone(), library.focus.clone());
        let read = move |picture: &Attachment| {
            files
                .as_ref()
                .map(|files| Picture::OnHost(files.file(&picture.file)))
        };
        let near = library.near();
        if thumbnails.read(cx).len() > near.len() * columns {
            let kept = of_rows(&pictures, near, columns);
            let kept = kept
                .filter_map(|(_, picture)| Some(read(picture)?.name()))
                .collect();
            thumbnails.update(cx, |thumbnails, cx| thumbnails.keep_only(&kept, cx));
        }
        let rows = cx.processor(move |_, rows: Range<usize>, window, cx| {
            let p = theme::palette(cx);
            let ahead = rows.end..rows.end + rows.len();
            thumbnails.update(cx, |thumbnails, cx| {
                for (_, picture) in of_rows(&pictures, ahead, columns) {
                    if let Some(picture) = read(picture) {
                        thumbnails.draw(&picture, TILE, window, cx);
                    }
                }
            });
            rows.map(|row| {
                let tiles = of_rows(&pictures, row..row + 1, columns).map(|(at, picture)| {
                    let file = picture.file.clone();
                    let read = read(picture);
                    let tile =
                        attachments::tile(("chat-media", at), picture, read, &thumbnails, TILE, p)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_picture(Album::Chat, file.clone(), window, cx);
                            }));
                    let named = div().debug_selector(move || format!("chat-media-{at}"));
                    offers(named, picture.clone(), keys.clone()).child(tile)
                });
                let tiles: Vec<_> = tiles.collect();
                let row = div().flex().gap(px(GAP)).px(px(ROUND)).pb(px(GAP));
                row.children(tiles).into_any_element()
            })
            .collect()
        });
        let view = cx.weak_entity();
        list::scrolling("chat-media-rows", count, &library.scroll, rows).on_prepaint(
            move |bounds, _, cx| {
                let room = f32::from(bounds.size.width) - 2. * ROUND + GAP;
                let fits = ((room / (TILE + GAP)).floor() as usize).max(1);
                if fits != columns {
                    cx.defer(move |cx| {
                        view.update(cx, |view, cx| view.set_columns(fits, cx)).ok();
                    });
                }
            },
        )
    }

    fn set_columns(&mut self, columns: usize, cx: &mut Context<Self>) {
        if let Some(library) = &mut self.library {
            library.columns = columns;
            cx.notify();
        }
    }
}

/// The pictures of `rows`, `columns` to each, with their places among all.
fn of_rows(
    pictures: &[Attachment],
    rows: Range<usize>,
    columns: usize,
) -> impl Iterator<Item = (usize, &Attachment)> {
    (pictures.iter().enumerate())
        .skip(rows.start * columns)
        .take(rows.len() * columns)
}
