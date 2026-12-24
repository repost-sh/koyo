//! A picture of the chat open in Koyo's viewer in its place (`docs/chat.md` 5.3), as the phone
//! opens one: over black, zoomed and moved about as a file tab's picture is, with what it's called,
//! what's done with it and the chat's others over it (`bars.rs`), which a click on it takes away
//! and another brings back, until Esc or the button back closes it and the keys go back to the
//! composer. The chat's pictures are side by side as pages, in the order the timeline shows them,
//! however far back (`library.rs`), to which it closes when it was opened from there: two fingers
//! moved across take them along (`glide.rs`), and the arrow keys, the buttons at its sides and the
//! strip go to the one before it and after it. Those attached to the message being written open so
//! too, from its tiles, and can be taken off it there (`album.rs`). It's drawn with the page, not
//! over it, as the glass on it is stacked over the page (`shell/glass.rs`).

use std::cell::Cell;
use std::collections::HashMap;
use std::iter;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement as _, KeyBinding, ParentElement as _, ScrollEvent,
    SharedString, StyleRefinement, Styled as _, Subscription, Task, Window, actions, black, div,
    px, white,
};
use koyo_agent::client::ClientError;
use koyo_agent::kept::Rendition;

use super::ChatView;
use crate::blocking;
use crate::chat::thumbnails::Thumbnails;
use crate::chat::timeline::{OpenPicture, Timeline};
use crate::glide::{Followed, Glide};
use crate::key_contexts::SIDEWAYS_ONCE;
use crate::modal::spinner;
use crate::viewer::{Clicked, Swiped, Viewer};

mod album;
mod bars;

pub(super) use album::Album;
use album::Place;

actions!(chat, [ClosePicture, PreviousPicture, NextPicture]);

/// Where a picture open over a chat has the keys.
const KEYS: &str = "ChatPicture";
/// The same with the keys in its viewer, whose own arrows move a zoomed picture about.
const IN_VIEWER: &str = "ChatPicture > Viewer";

pub(in crate::chat) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", ClosePicture, Some(KEYS)),
        KeyBinding::new("left", PreviousPicture, Some(KEYS)),
        KeyBinding::new("right", NextPicture, Some(KEYS)),
        KeyBinding::new("left", PreviousPicture, Some(IN_VIEWER)),
        KeyBinding::new("right", NextPicture, Some(IN_VIEWER)),
    ]);
}

/// The room between two pictures side by side, which shows only as one goes to the next.
const GAP: f32 = 20.;

/// The picture open in the chat's place, with those beside it.
pub(in crate::chat) struct Opened {
    /// What it's one of.
    album: Album,
    /// The file it is, by its name in its album.
    pub(in crate::chat) file: String,
    /// It and the one to each side of it, by their files, each drawn before it's gone to.
    pages: HashMap<String, Page>,
    /// What has the keys until its viewer does.
    focus: FocusHandle,
    /// Where it is from where it rests, as two fingers move it or a spring does, since it last moved
    /// by itself; and how wide it's laid out.
    glide: Glide,
    settling: Option<Instant>,
    width: Rc<Cell<f32>>,
    /// The small copies its strip draws, and which of the chat's pictures it was gone to from at
    /// once, from where the strip slides by itself.
    thumbnails: Entity<Thumbnails>,
    slid_from: Option<usize>,
    /// How far the strip was moved since it last went on.
    moved: f32,
    /// Whether it's alone, all that's over it gone, as a click on it has it until another.
    bare: bool,
}

/// A picture of the chat, whole, as far as it's got.
struct Page {
    showing: Showing,
    _reading: Task<()>,
}

/// How far a picture has got.
enum Showing {
    Reading,
    Viewer {
        viewer: Entity<Viewer>,
        _heard: [Subscription; 2],
    },
    Failed(SharedString),
}

impl Opened {
    fn viewer_of(&self, file: &str) -> Option<&Entity<Viewer>> {
        match &self.pages.get(file)?.showing {
            Showing::Viewer { viewer, .. } => Some(viewer),
            Showing::Reading | Showing::Failed(_) => None,
        }
    }

    /// What shows it, once it's read.
    pub(in crate::chat) fn viewer(&self) -> Option<&Entity<Viewer>> {
        self.viewer_of(&self.file)
    }

    /// Where it is on this client, once it's read.
    fn path(&self, cx: &App) -> Option<PathBuf> {
        Some(self.viewer()?.read(cx).path().to_owned())
    }

    /// From one picture's place to the next one's.
    fn step(&self) -> f32 {
        self.width.get() + GAP
    }

    /// Gives the keys to its viewer, once it has one, unless they went elsewhere.
    fn take_keys(&self, window: &mut Window, cx: &mut App) {
        if self.focus.contains_focused(window, cx)
            && let Some(viewer) = self.viewer()
        {
            window.focus(&viewer.read(cx).focus_handle(cx), cx);
        }
    }
}

impl ChatView {
    /// A person clicked a picture of the chat: it opens over the chat, and takes the keys.
    pub(super) fn picture_clicked(
        &mut self,
        _: &Entity<Timeline>,
        OpenPicture(file): &OpenPicture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_picture(Album::Chat, file.clone(), window, cx);
    }

    /// Opens the picture `file` of `album` over the chat, with the keys.
    pub(in crate::chat) fn open_picture(
        &mut self,
        album: Album,
        file: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.picture = Some(Opened {
            album,
            file,
            pages: HashMap::new(),
            focus,
            glide: Glide::default(),
            settling: None,
            width: Rc::default(),
            thumbnails: Thumbnails::new(&self.chats, cx),
            slid_from: None,
            moved: 0.,
            bare: false,
        });
        if album == Album::Chat {
            self.follow_pictures(cx);
        }
        cx.notify();
    }

    /// Goes to the picture `file` of the album open.
    fn go_to(&mut self, file: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.picture else {
            return;
        };
        open.file = file;
        open.slid_from = None;
        window.focus(&open.focus, cx);
        cx.notify();
    }

    /// Has the open picture and the one to each side of it read, unless they were, and drawn, and
    /// lets go of the others. Called once the chat rendered, so it follows whatever changed the
    /// album or the picture open.
    pub(super) fn ready_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.picture else {
            return;
        };
        let album = open.album;
        let beside =
            (self.picture_place(cx)).map_or([None, None], |place| [place.before(), place.after()]);
        let near: Vec<_> = iter::once(open.file.clone())
            .chain(beside.into_iter().flatten())
            .collect();
        let missing: Vec<_> = (near.iter())
            .filter(|file| !open.pages.contains_key(*file))
            .cloned()
            .collect();
        for file in missing {
            let Some(read) = self.picture_from(album, &file, cx) else {
                continue;
            };
            let here = blocking::spawn(cx.background_executor(), move |may| {
                read.here(Rendition::Whole, may)
            });
            let named = file.clone();
            let reading = cx.spawn_in(window, async move |this, cx| {
                let here = here.await;
                this.update_in(cx, |this, window, cx| {
                    this.page_read(&named, here, window, cx);
                })
                .ok();
            });
            if let Some(open) = &mut self.picture {
                let page = Page {
                    showing: Showing::Reading,
                    _reading: reading,
                };
                open.pages.insert(file, page);
            }
        }
        if let Some(open) = &mut self.picture {
            open.pages.retain(|file, _| near.contains(file));
            open.take_keys(window, cx);
        }
    }

    /// What reading the picture `file` came to shows in its place.
    fn page_read(
        &mut self,
        file: &str,
        here: Result<PathBuf, ClientError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let showing = match here {
            Ok(path) => {
                let viewer = cx.new(|cx| Viewer::alone(path, cx));
                let swiped =
                    cx.subscribe_in(&viewer, window, |this, _, Swiped(event), window, cx| {
                        this.swiped(event, window, cx);
                    });
                let clicked = cx.subscribe(&viewer, |this, _, _: &Clicked, cx| {
                    if let Some(open) = &mut this.picture {
                        open.bare = !open.bare;
                        cx.notify();
                    }
                });
                Showing::Viewer {
                    viewer,
                    _heard: [swiped, clicked],
                }
            }
            Err(error) => Showing::Failed(format!("This picture couldn't be read: {error}").into()),
        };
        if let Some(open) = &mut self.picture
            && let Some(page) = open.pages.get_mut(file)
        {
            page.showing = showing;
            cx.notify();
        }
    }

    /// The host's reached again: what couldn't be read of it is asked for again.
    pub(super) fn ask_pictures_again(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.picture {
            (open.pages).retain(|_, page| !matches!(page.showing, Showing::Failed(_)));
        }
        self.list_pictures(cx);
        cx.notify();
    }

    /// Two fingers moved over the pictures: they go with them, and let go, on to the next or back.
    fn swiped(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ends = (self.picture_place(cx)).map_or((false, false), |place| {
            (place.before().is_some(), place.after().is_some())
        });
        let Some(open) = &mut self.picture else {
            return;
        };
        match open.glide.follow(event, open.step(), ends) {
            Followed::Nothing => {}
            Followed::Began => open.settling = None,
            Followed::Moved => cx.notify(),
            Followed::LetGo(step) => self.turn(step, window, cx),
        }
    }

    /// Goes one picture on (1) or back (-1), if there's one, or to rest (0), from where the
    /// pictures are: they slide there, or are there at once for a person who'd have less move. It
    /// starts no further off than the one beside, which is as far as they're drawn, however fast
    /// it's asked again.
    fn turn(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let beside = self.picture_place(cx).and_then(|place| match step {
            1 => place.after(),
            -1 => place.before(),
            _ => None,
        });
        let now = cx.background_executor().now();
        if let Some(open) = &mut self.picture {
            if beside.is_some() {
                let page = open.step();
                let from = open.glide.offset + step as f32 * page;
                open.glide.offset = from.clamp(-page, page);
            }
            open.settling = Some(now);
            if cx.reduce_motion() {
                open.glide.rest();
                open.settling = None;
            }
        }
        if let Some(file) = beside {
            self.go_to(file, window, cx);
        }
        cx.notify();
    }

    /// Moves the pictures on by the time since they last moved, asking for the next frame until they
    /// rest. Called as the chat renders, so they move once a frame, as the display refreshes.
    pub(super) fn step_pictures(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(open) = &mut self.picture else {
            return;
        };
        let Some(last) = open.settling else {
            return;
        };
        let now = cx.background_executor().now();
        open.glide.spring(0., now.duration_since(last));
        open.settling = Some(now);
        if open.glide.is_at_rest() {
            open.glide.rest();
            open.settling = None;
        } else {
            window.request_animation_frame();
        }
    }

    fn previous_picture(
        &mut self,
        _: &PreviousPicture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.turn(-1, window, cx);
    }

    fn next_picture(&mut self, _: &NextPicture, window: &mut Window, cx: &mut Context<Self>) {
        self.turn(1, window, cx);
    }

    /// The picture closes, and the keys go back to the library it was opened from, or else to the
    /// composer, or the bar in its place.
    fn close_picture(&mut self, _: &ClosePicture, window: &mut Window, cx: &mut Context<Self>) {
        self.picture = None;
        self.forget_pictures();
        let back = (self.library_focus()).unwrap_or_else(|| self.focus_handle(cx));
        window.focus(&back, cx);
        cx.notify();
    }

    /// The picture open in the chat's place, if one is.
    pub(super) fn picture_shown(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.picture.as_ref()?;
        let laid = open.width.get() > 0.;
        let place = self.picture_place(cx);
        let near = (place.as_ref().filter(|_| laid))
            .map(|place| [(-1., place.before()), (1., place.after())]);
        let beside = near
            .into_iter()
            .flatten()
            .filter_map(|(side, file)| Some((side, file?)));
        let places = iter::once((0., open.file.clone())).chain(beside);
        let pages: Vec<_> = places
            .map(|(side, file)| {
                let at = open.glide.offset + side * open.step();
                let showing = open.pages.get(&file).map(|page| &page.showing);
                div()
                    .debug_selector(move || format!("chat-picture-page-{file}"))
                    .absolute()
                    .top_0()
                    .left(px(at))
                    .size_full()
                    .child(shown(showing))
            })
            .collect();
        let width = Rc::clone(&open.width);
        let bars =
            (place.filter(|_| !open.bare)).map(|place| self.bars(open, &place, window, cx));
        let shown = div()
            .id("chat-picture")
            .debug_selector(|| "chat-picture".into())
            .track_focus(&open.focus)
            .key_context(&*format!("{KEYS} {SIDEWAYS_ONCE}"))
            .on_action(cx.listener(Self::close_picture))
            .on_action(cx.listener(Self::previous_picture))
            .on_action(cx.listener(Self::next_picture))
            .absolute()
            .inset_0()
            .bg(black())
            .overflow_hidden()
            .on_scroll(cx.listener(Self::swiped))
            .on_prepaint(move |bounds, _, _| width.set(bounds.size.width.as_f32()))
            .children(pages)
            .children(bars);
        Some(shown.into_any_element())
    }
}

/// A picture as far as it's got.
fn shown(showing: Option<&Showing>) -> AnyElement {
    match showing {
        Some(Showing::Viewer { viewer, .. }) => AnyView::from(viewer.clone())
            .cached(StyleRefinement::default().size_full())
            .into_any_element(),
        Some(Showing::Failed(why)) => middle().child(why.clone()).into_any_element(),
        Some(Showing::Reading) | None => middle()
            .child(spinner(white().opacity(0.6)))
            .into_any_element(),
    }
}

/// The middle of the tab, for what's said there while no picture shows.
fn middle() -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .px_12()
        .text_sm()
        .text_color(white().opacity(0.6))
}
