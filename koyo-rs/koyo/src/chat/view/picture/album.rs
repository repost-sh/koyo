//! What a picture open over a chat is one of (`docs/chat.md` 5.3), as the phone has it
//! (`PictureAlbum.swift`): the chat's own pictures, on its host, or those attached to the message
//! being written, which are files of the draft's here, and which it can take off the message.

use std::rc::Rc;

use gpui_kit::{App, Context, Window};
use koyo_agent::model::Attachment;

use super::ClosePicture;
use crate::chat::thumbnails::Picture;
use crate::chat::view::ChatView;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::chat) enum Album {
    Chat,
    Draft,
}

/// Where a picture is in its album, which is `all`.
pub(super) struct Place {
    pub(super) at: usize,
    pub(super) all: Rc<[Attachment]>,
}

impl Place {
    pub(super) fn picture(&self) -> Option<&Attachment> {
        self.all.get(self.at)
    }

    /// The file of the picture before it.
    pub(super) fn before(&self) -> Option<String> {
        let before = self.all.get(self.at.checked_sub(1)?)?;
        Some(before.file.clone())
    }

    /// The file of the picture after it.
    pub(super) fn after(&self) -> Option<String> {
        Some(self.all.get(self.at + 1)?.file.clone())
    }
}

impl ChatView {
    /// The pictures of `album`, in the order they show.
    fn pictures_of(&self, album: Album, cx: &App) -> Rc<[Attachment]> {
        match album {
            Album::Chat => self.pictures(),
            Album::Draft => (self.composer.read(cx).kept_attachments())
                .filter(|attachment| attachment.is_picture())
                .cloned()
                .collect(),
        }
    }

    /// Where the picture `file` of `album` is read from; none with no host, or no draft, to have it.
    pub(super) fn picture_from(&self, album: Album, file: &str, cx: &App) -> Option<Picture> {
        match album {
            Album::Chat => {
                let files = self.chats.read(cx).host_files()?;
                Some(Picture::OnHost(files.file(file)))
            }
            Album::Draft => self.composer.read(cx).attached_picture(file, cx),
        }
    }

    /// Where the open picture is in its album; none once it has it no more.
    pub(super) fn picture_place(&self, cx: &App) -> Option<Place> {
        let open = self.picture.as_ref()?;
        let all = self.pictures_of(open.album, cx);
        let at = all.iter().position(|picture| picture.file == open.file)?;
        Some(Place { at, all })
    }

    /// Takes the open picture off the message being written, and shows the one after it, or before
    /// it, or the chat again once there's none.
    pub(super) fn remove_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.picture_place(cx) else {
            return;
        };
        let Some(gone) = place.picture().map(|picture| picture.file.clone()) else {
            return;
        };
        match place.after().or_else(|| place.before()) {
            Some(beside) => self.go_to(beside, window, cx),
            None => self.close_picture(&ClosePicture, window, cx),
        }
        (self.composer).update(cx, |composer, cx| composer.detach_file(&gone, cx));
    }
}
