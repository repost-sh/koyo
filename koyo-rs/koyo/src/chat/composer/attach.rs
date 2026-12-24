//! What's attached to the message being written (`docs/chat.md` 5.3): pasted, dropped or chosen,
//! or read back from the host with a message taken back, each shown as a tile above what's typed
//! from the moment it's asked for, while it's kept off the main thread; or a picture of the chat
//! included in it, which its host has. A click on a picture opens it over the chat (`view/picture.rs`).
//! What's sent goes with the message; anything else goes with its tile.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::attachment::{AttachmentMedia, AttachmentStatus};
use gpui_kit::{
    App, AppContext as _, Axis, ClickEvent, ClipboardItem, Context, Div, ExternalPaths,
    InteractiveElement as _, ParentElement as _, PathPromptOptions, Styled as _, Task, Window, div,
    px,
};
use koyo_agent::model::Attachment;

use super::{ChatComposer, ComposerEvent};
use crate::blocking;
use crate::chat::attachments::{self, Source};
use crate::chat::drafts::{self, Drafted};
use crate::chat::host_files;
use crate::chat::thumbnails::Picture;
use crate::theme::Palette;

/// How wide and tall a tile of a picture is.
const TILE: f32 = 56.;

/// Something attached, or on its way to being.
pub(super) struct Attached {
    /// Tells its tile from the others.
    id: usize,
    /// What the message will name, once it's kept.
    kept: Option<Drafted>,
    _keeping: Task<()>,
}

#[cfg(test)]
impl Attached {
    pub(super) fn id(&self) -> usize {
        self.id
    }
}

impl ChatComposer {
    /// Whether something's on its way to being attached, which a message waits for.
    pub(super) fn attaching(&self) -> bool {
        self.attached.iter().any(|attached| attached.kept.is_none())
    }

    /// Attaches `sources`, each with a tile at once, kept off the main thread.
    pub(in crate::chat) fn attach(&mut self, sources: Vec<Source>, cx: &mut Context<Self>) {
        let Some(folder) = self.attachments.clone() else {
            return;
        };
        for source in sources {
            let folder = folder.clone();
            let kept = cx.background_spawn(async move { attachments::keep(source, &folder) });
            self.keeping(kept, cx);
        }
        self.error = None;
        cx.notify();
    }

    /// Attaches the host's files of `attachments`, a message's taken back, each with a tile at
    /// once, read into the draft off the main thread.
    pub(super) fn attach_from_host(&mut self, attachments: Vec<Attachment>, cx: &mut Context<Self>) {
        let (Some(folder), Some(client)) = (self.attachments.clone(), self.chats.read(cx).client())
        else {
            return;
        };
        for attachment in attachments {
            let (folder, client) = (folder.clone(), Arc::clone(&client));
            let kept = blocking::spawn(cx.background_executor(), move |may| {
                host_files::into_draft(&client, &attachment, &folder, may)
            });
            self.keeping(kept, cx);
        }
        cx.notify();
    }

    /// Keeps what's attached in `folder`, a test's own.
    #[cfg(test)]
    pub(in crate::chat) fn keep_attached_in(&mut self, folder: PathBuf) {
        self.attachments = Some(folder);
    }

    /// Attaches `picture`, one of the chat's, for the person to say something of it, unless it is
    /// already: its host has it, so nothing's read.
    pub(in crate::chat) fn include(&mut self, picture: Attachment, cx: &mut Context<Self>) {
        let picture = Drafted {
            attachment: picture,
            on_host: true,
        };
        if self.drafted().any(|drafted| *drafted == picture) {
            return;
        }
        self.give_back_attached(vec![picture]);
        cx.notify();
    }

    /// A tile for what `kept` keeps, which has it once that's done.
    fn keeping(&mut self, kept: Task<Result<Attachment, String>>, cx: &mut Context<Self>) {
        let id = self.next_tile();
        let keeping = cx.spawn(async move |this, cx| {
            let kept = kept.await;
            this.update(cx, |this, cx| this.was_kept(id, kept, cx)).ok();
        });
        self.attached.push(Attached {
            id,
            kept: None,
            _keeping: keeping,
        });
    }

    fn next_tile(&mut self) -> usize {
        self.tiles_made += 1;
        self.tiles_made - 1
    }

    fn was_kept(&mut self, id: usize, kept: Result<Attachment, String>, cx: &mut Context<Self>) {
        match kept {
            Ok(kept) => {
                if let Some(attached) = self.attached.iter_mut().find(|held| held.id == id) {
                    attached.kept = Some(Drafted {
                        attachment: kept,
                        on_host: false,
                    });
                }
            }
            Err(why) => {
                log::warn!("{why}");
                self.attached.retain(|held| held.id != id);
                self.error = Some(why.into());
            }
        }
        cx.notify();
    }

    /// `paths`, dropped or chosen, are attached.
    pub(in crate::chat) fn attach_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        self.attach(paths.iter().cloned().map(Source::File).collect(), cx);
    }

    /// Takes the keys' way of pasting: pictures and files are attached rather than typed.
    pub(super) fn takes_paste(
        &self,
        cx: &Context<Self>,
    ) -> impl Fn(&ClipboardItem, &mut Window, &mut App) -> bool + 'static {
        let composer = cx.weak_entity();
        move |pasted, _, cx| {
            let sources = attachments::sources_of(pasted);
            !sources.is_empty()
                && composer
                    .update(cx, |composer, cx| composer.attach(sources, cx))
                    .is_ok()
        }
    }

    /// Asks the person which files to attach.
    pub(super) fn choose_files(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await {
                this.update(cx, |this, cx| this.attach_paths(&paths, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Everything attached, for a message that's going, which it now goes with.
    pub(super) fn take_attached(&mut self) -> Vec<Drafted> {
        std::mem::take(&mut self.attached)
            .into_iter()
            .filter_map(|held| held.kept)
            .collect()
    }

    /// Attaches what's kept already: a message didn't go, so what it attached comes back.
    pub(super) fn give_back_attached(&mut self, attachments: Vec<Drafted>) {
        for kept in attachments {
            let id = self.next_tile();
            self.attached.push(Attached {
                id,
                kept: Some(kept),
                _keeping: Task::ready(()),
            });
        }
    }

    /// Takes a tile away, and what it kept with it.
    pub(super) fn detach(&mut self, id: usize, cx: &mut Context<Self>) {
        let (gone, left) = std::mem::take(&mut self.attached)
            .into_iter()
            .partition(|held| held.id == id);
        self.attached = left;
        self.forget(gone, cx);
        cx.notify();
    }

    /// The same for what's kept as `file`.
    pub(in crate::chat) fn detach_file(&mut self, file: &str, cx: &mut Context<Self>) {
        let is = |held: &&Attached| {
            (held.kept.as_ref()).is_some_and(|kept| kept.attachment.file == file)
        };
        if let Some(id) = self.attached.iter().find(is).map(|held| held.id) {
            self.detach(id, cx);
        }
    }

    /// Where the picture attached as `file` is read from: the draft's folder, or its host.
    pub(in crate::chat) fn attached_picture(&self, file: &str, cx: &App) -> Option<Picture> {
        let drafted = self.drafted().find(|drafted| drafted.attachment.file == file)?;
        if drafted.on_host {
            let files = self.chats.read(cx).host_files()?;
            return Some(Picture::OnHost(files.file(file)));
        }
        Some(Picture::Here(self.attachments.as_ref()?.join(file)))
    }

    /// The draft's own files of `attached`, which no message will name.
    pub(super) fn forget(&self, attached: Vec<Attached>, cx: &App) {
        let kept = attached.into_iter().filter_map(|held| held.kept).collect();
        attachments::forget(self.attachments.clone(), drafts::own(kept), cx);
    }

    /// What's attached that a message could name, as its draft keeps it.
    pub(super) fn drafted(&self) -> impl Iterator<Item = &Drafted> {
        self.attached.iter().filter_map(|held| held.kept.as_ref())
    }

    /// The same, as the message would.
    pub(in crate::chat) fn kept_attachments(&self) -> impl Iterator<Item = &Attachment> {
        self.drafted().map(|drafted| &drafted.attachment)
    }

    /// The tiles, if anything's attached.
    pub(super) fn tiles(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        (!self.attached.is_empty()).then(|| {
            div().flex().flex_wrap().gap_2().children(
                self.attached
                    .iter()
                    .map(|attached| self.tile(attached, p, cx)),
            )
        })
    }

    fn tile(&self, attached: &Attached, p: Palette, cx: &Context<Self>) -> Div {
        let id = attached.id;
        let keyed = ("chat-attached", id);
        let tile = match &attached.kept {
            Some(Drafted { attachment: kept, .. }) => {
                let read = self.attached_picture(&kept.file, cx);
                let tile = attachments::tile(keyed, kept, read, &self.thumbnails, TILE, p);
                if kept.is_picture() {
                    let file = kept.file.clone();
                    tile.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(ComposerEvent::PictureClicked(file.clone()));
                    }))
                } else {
                    tile
                }
            }
            None => attachments::bare_tile(keyed, p)
                .status(AttachmentStatus::Processing)
                .axis(Axis::Vertical)
                .size(px(TILE))
                .media(AttachmentMedia::new()),
        };
        let removed = cx.listener(move |this, _: &ClickEvent, _, cx| this.detach(id, cx));
        div()
            .debug_selector(move || format!("chat-attached-{id}"))
            .child(tile.on_remove(removed))
    }

    /// `surface`, which takes files let go over it. It's the surface rather than what holds it, as
    /// what's on the card blocks the pointer from what's behind.
    pub(super) fn takes_drops(surface: Div, p: Palette, cx: &Context<Self>) -> Div {
        surface
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(p.selected))
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, _, cx| {
                this.attach_paths(dropped.paths(), cx);
            }))
    }
}
