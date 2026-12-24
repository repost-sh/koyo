//! The small copies of pictures that tiles draw (`docs/chat.md` 5.3), each read and decoded once,
//! off the main thread, at the size it's drawn. The view whose tiles they are keeps them, so they
//! leave memory, the GPU's too, as it goes, or before, once it says which of them it still draws.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, Entity, EntityId, ImageCacheError, RenderImage, Subscription, Task,
    WeakEntity, Window,
};
use koyo_agent::client::ClientError;
use koyo_agent::kept::Rendition;

use super::host_files::{self, HostFile};
use super::{Chats, ChatsEvent};
use crate::blocking::{self, Blocking};
use crate::viewer::{filling, release, within};

/// Where a tile's picture is read from: a draft's file on this client, or a message's on the host.
#[derive(Clone)]
pub(super) enum Picture {
    Here(PathBuf),
    OnHost(HostFile),
}

pub(super) type Read = Result<Arc<RenderImage>, ImageCacheError>;

/// A picture's small copy: none until it's read.
struct Thumbnail {
    read: Option<Read>,
    /// The view that draws it.
    view: EntityId,
    _drawing: Task<()>,
}

/// A small copy asked for: what tells it from another, and where it's read from.
struct Asked {
    key: Key,
    picture: Picture,
}

/// A picture's name and how it's drawn, in pixels.
type Key = (PathBuf, Drawn);

/// How a picture is drawn: its middle filling a square that wide, or all of it, that high at most.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Drawn {
    Filling(u32),
    Within(u32),
}

/// The small copies the tiles of one view draw, all of one host's or of a draft's. Those asked for
/// as the view is drawn are read from the host together, once it has been; one that couldn't be is
/// read again once the host is reached again.
pub(super) struct Thumbnails {
    known: HashMap<Key, Thumbnail>,
    asked: Vec<Asked>,
    _reached: Subscription,
}

impl Thumbnails {
    /// Those of a view of a chat of `chats`' host.
    pub(super) fn new(chats: &Entity<Chats>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            cx.on_release(|this: &mut Self, cx| this.keep_only(&HashSet::new(), cx))
                .detach();
            let reached = cx.subscribe(chats, |this: &mut Self, _, event, cx| {
                if matches!(event, ChatsEvent::Reached) {
                    this.ask_again(cx);
                }
            });
            Thumbnails {
                known: HashMap::new(),
                asked: Vec::new(),
                _reached: reached,
            }
        })
    }

    /// Forgets those that couldn't be read, which their views ask for as they're drawn again.
    fn ask_again(&mut self, cx: &mut App) {
        let unread = |thumbnail: &Thumbnail| matches!(thumbnail.read, Some(Err(_)));
        for (_, thumbnail) in self.known.extract_if(|_, thumbnail| unread(thumbnail)) {
            App::notify(cx, thumbnail.view);
        }
    }

    /// `picture` filling a square `side` wide, once it's read; the view being drawn is drawn again
    /// then.
    pub(super) fn draw(
        &mut self,
        picture: &Picture,
        side: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Read> {
        self.drawn(picture, Drawn::Filling(pixels(side, window)), window, cx)
    }

    /// `picture` whole, `high` at most, as `draw` draws one.
    pub(super) fn draw_whole(
        &mut self,
        picture: &Picture,
        high: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Read> {
        self.drawn(picture, Drawn::Within(pixels(high, window)), window, cx)
    }

    fn drawn(
        &mut self,
        picture: &Picture,
        drawn: Drawn,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Read> {
        let key = (picture.name(), drawn);
        if let Some(known) = self.known.get(&key) {
            return known.read.clone();
        }
        let waiting = Thumbnail {
            read: None,
            view: window.current_view(),
            _drawing: Task::ready(()),
        };
        self.known.insert(key.clone(), waiting);
        if self.asked.is_empty() {
            cx.spawn(async move |this, cx| Self::read_asked(&this, cx).await)
                .detach();
        }
        self.asked.push(Asked {
            key,
            picture: picture.clone(),
        });
        None
    }

    /// Reads those asked for so far, then has each drawn small.
    async fn read_asked(this: &WeakEntity<Self>, cx: &mut AsyncApp) {
        let Ok(asked) = this.update(cx, |this, _| std::mem::take(&mut this.asked)) else {
            return;
        };
        let of_host: Vec<_> = (asked.iter())
            .filter_map(|asked| match &asked.picture {
                Picture::OnHost(file) => Some(file.clone()),
                Picture::Here(_) => None,
            })
            .collect();
        let here = cx.update(|cx| {
            blocking::spawn(cx.background_executor(), move |may| {
                host_files::thumbnails(&of_host, may)
            })
        });
        let here = here.await.unwrap_or_else(|error| {
            log::warn!("a chat's pictures couldn't be read: {error}");
            HashMap::new()
        });
        this.update(cx, |this, cx| {
            for Asked { key, picture } in asked {
                let path = match picture {
                    Picture::Here(path) => Some(path),
                    Picture::OnHost(_) => here.get(&key.0).cloned(),
                };
                this.draw_small(key, path, cx);
            }
        })
        .ok();
    }

    /// Draws the file at `path` as `key` says, off the main thread; with none, says it wasn't read.
    fn draw_small(
        &mut self,
        key: Key,
        path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let drawn = key.1;
        let drawing = blocking::spawn(cx.background_executor(), move |_| {
            let path = path.ok_or("its host couldn't read it")?;
            match drawn {
                Drawn::Filling(side) => filling(&path, side),
                Drawn::Within(high) => within(&path, high),
            }
        });
        let Some(thumbnail) = self.known.get_mut(&key) else {
            return;
        };
        thumbnail._drawing = cx.spawn(async move |this, cx| {
            let read = drawing
                .await
                .map_err(|why| ImageCacheError::Asset(why.into()));
            this.update(cx, |this, cx| {
                if let Some(thumbnail) = this.known.get_mut(&key) {
                    thumbnail.read = Some(read);
                    App::notify(cx, thumbnail.view);
                }
            })
            .ok();
        });
    }

    /// Lets go of every picture but those named `kept`, which are all the view draws now.
    pub(super) fn keep_only(&mut self, kept: &HashSet<PathBuf>, cx: &mut App) {
        let gone = self
            .known
            .extract_if(|(picture, _), _| !kept.contains(picture));
        let gone = gone
            .filter_map(|(_, thumbnail)| thumbnail.read?.ok())
            .collect();
        release(gone, cx);
    }

    /// How many it has, or is reading.
    pub(super) fn len(&self) -> usize {
        self.known.len()
    }
}

/// An image of `picture`'s small copy, filling a square `side` wide.
pub(super) fn filling_square(
    thumbnails: &Entity<Thumbnails>,
    picture: Picture,
    side: f32,
) -> impl Fn(&mut Window, &mut App) -> Option<Read> + use<> {
    let thumbnails = thumbnails.clone();
    move |window, cx| {
        thumbnails.update(cx, |thumbnails, cx| {
            thumbnails.draw(&picture, side, window, cx)
        })
    }
}

/// An image of `picture`'s small copy, all of it, `high` at most.
pub(super) fn whole(
    thumbnails: &Entity<Thumbnails>,
    picture: Picture,
    high: f32,
) -> impl Fn(&mut Window, &mut App) -> Option<Read> + use<> {
    let thumbnails = thumbnails.clone();
    move |window, cx| {
        thumbnails.update(cx, |thumbnails, cx| {
            thumbnails.draw_whole(&picture, high, window, cx)
        })
    }
}

/// `points` of the window's, in pixels.
fn pixels(points: f32, window: &Window) -> u32 {
    (points * window.scale_factor()).ceil() as u32
}

impl Picture {
    /// Where it is on this client as `rendition`, read from the host the first time if it's there; a
    /// draft's is here, whole.
    pub(super) fn here(
        &self,
        rendition: Rendition,
        may: Blocking<'_>,
    ) -> Result<PathBuf, ClientError> {
        match self {
            Picture::Here(path) => Ok(path.clone()),
            Picture::OnHost(file) => file.here(rendition, may),
        }
    }

    /// What tells it from another: where it's kept, or would be.
    pub(super) fn name(&self) -> PathBuf {
        match self {
            Picture::Here(path) => path.clone(),
            Picture::OnHost(file) => file.name(),
        }
    }
}
