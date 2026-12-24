//! What a picture of the chat offers where it's held down or right-clicked, in the chat and in its
//! library, as the phone's does (`PictureMenu.swift`): including it in the message being written,
//! copying it or its path, sharing it and opening it elsewhere.

use std::path::PathBuf;
use std::{fs, io};

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{
    Action, App, Bounds, ClipboardItem, Context, Image, ImageFormat, Pixels, Point, Window, px,
    size,
};
use koyo_agent::client::ClientError;
use koyo_agent::kept::Rendition;
use koyo_agent::model::Attachment;

use super::ChatView;
use super::library::CloseMedia;
use crate::blocking::{self, Blocking};
use crate::native::share::{Shared, Side, share};

/// Something done with `picture`, chosen from the menu opened at `at`.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = chat, no_json)]
pub(in crate::chat) struct OnPicture {
    pub(in crate::chat) picture: Attachment,
    pub(in crate::chat) does: Does,
    pub(in crate::chat) at: Point<Pixels>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::chat) enum Does {
    /// Puts it in the message being written.
    Include,
    Copy,
    /// Copies where its file is on this computer.
    CopyPath,
    Share,
    Open,
}

/// The menu of `picture`, opened at `at`.
pub(in crate::chat) fn menu(picture: &Attachment, at: Point<Pixels>) -> NativeMenu {
    let on = |does| {
        let picture = picture.clone();
        Box::new(OnPicture { picture, does, at })
    };
    NativeMenu::new()
        .menu("Include in Message", on(Does::Include))
        .separator()
        .menu("Copy", on(Does::Copy))
        .menu("Copy Path", on(Does::CopyPath))
        .menu("Share", on(Does::Share))
        .menu("Open in Default App", on(Does::Open))
}

impl ChatView {
    /// A person chose what to do with a picture: included, it joins the message being written, which
    /// has the keys; the rest is done with the file, read from the host if it wasn't.
    pub(super) fn on_picture(
        &mut self,
        OnPicture { picture, does, at }: &OnPicture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match does {
            Does::Include => self.include(picture.clone(), window, cx),
            Does::Copy => {
                let Some(format) = ImageFormat::from_mime_type(&picture.mime) else {
                    return;
                };
                let image = move |path, _: Blocking<'_>| {
                    Ok(Image::from_bytes(format, fs::read::<PathBuf>(path)?))
                };
                self.with_file(picture, image, window, cx, |image, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                });
            }
            Does::CopyPath => {
                self.with_file(picture, |path, _| Ok(path), window, cx, |path, _, cx| {
                    let path = path.to_string_lossy().into_owned();
                    cx.write_to_clipboard(ClipboardItem::new_string(path));
                });
            }
            Does::Share => {
                let beside = Bounds::new(*at, size(px(1.), px(1.)));
                self.with_file(picture, |path, _| Ok(path), window, cx, move |path, window, cx| {
                    share(Shared::File(path), beside, Side::Below, window, cx);
                });
            }
            Does::Open => {
                self.with_file(picture, |path, _| Ok(path), window, cx, |path, _, cx| {
                    cx.open_with_system(&path);
                });
            }
        }
    }

    /// Has `then` do something with what `read` makes of `picture`'s file, read from the host if it
    /// wasn't, off the main thread.
    fn with_file<T: Send + 'static>(
        &self,
        picture: &Attachment,
        read: impl FnOnce(PathBuf, Blocking<'_>) -> io::Result<T> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(T, &mut Window, &mut App) + 'static,
    ) {
        let Some(files) = self.chats.read(cx).host_files() else {
            return;
        };
        let file = files.file(&picture.file);
        let here = blocking::spawn(cx.background_executor(), move |may| {
            let path = file.here(Rendition::Whole, may)?;
            Ok::<_, ClientError>(read(path, may)?)
        });
        cx.spawn_in(window, async move |_, cx| match here.await {
            Ok(here) => {
                cx.update(|window, cx| then(here, window, cx)).ok();
            }
            Err(error) => log::warn!("a picture couldn't be read: {error}"),
        })
        .detach();
    }

    /// `picture` joins the message being written, over the chat with its library closed.
    fn include(&mut self, picture: Attachment, window: &mut Window, cx: &mut Context<Self>) {
        let Some(composer) = self.composer_on_show().cloned() else {
            return;
        };
        self.close_library(&CloseMedia, window, cx);
        composer.update(cx, |composer, cx| composer.include(picture, cx));
    }
}
