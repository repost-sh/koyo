//! What's being written in each chat and isn't sent yet (`docs/chat.md` 5.2): a draft for each
//! thread, and one for the new chat of each worktree, there again when the chat next opens, after
//! a restart too. They're kept on this client, whatever host the chat is on, in one folder of the
//! app's data with the files they attach (`docs/remote.md` 6.4), written a moment after a change,
//! with what's typed meanwhile, and on the way out (`kept_file`). A thread's is kept by its id,
//! which its host minted and no other host's thread has, and which it keeps as its worktree
//! moves; a new chat's by its worktree's id (`docs/hosts.md` 3.2, 5.1). A composer takes up its
//! chat's draft to write to and is the only one that does: two couldn't both own the files it
//! attaches, which the draft keeps until they're sent or taken away. A file no draft names as
//! the app starts, one a message on its way took when the app ended, goes then.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{App, Global};
use koyo_agent::ids::ThreadId;
use koyo_agent::model::Attachment;
use serde::{Deserialize, Serialize};

use super::attachments;
#[cfg(test)]
use crate::blocking;
use crate::blocking::Blocking;
use crate::kept_file::{self, KeptFile};
use crate::place::WorktreeId;
use crate::place::before::Naming;
use crate::settings;

mod carry;

const SAVE_DELAY: Duration = Duration::from_millis(300);
/// The folder of the app's data they're kept in.
const FOLDER: &str = "chat-drafts";
/// The file of that folder they're written to.
const FILE: &str = "drafts.json";
/// The folder in that one the files they attach are kept in.
const FILES: &str = "files";

/// What's been written and attached, and where the caret is in it, in bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Draft {
    pub(super) text: String,
    pub(super) cursor: usize,
    pub(super) attachments: Vec<Drafted>,
}

/// A file a draft attaches: one of its own, kept with the drafts until it goes up with the message,
/// or one the chat's host has already, as a picture of the chat, which the message names there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Drafted {
    #[serde(flatten)]
    pub(super) attachment: Attachment,
    #[serde(default)]
    pub(super) on_host: bool,
}

/// The files of `attached` that are the draft's own.
pub(super) fn own(attached: Vec<Drafted>) -> Vec<Attachment> {
    (attached.into_iter())
        .filter(|drafted| !drafted.on_host)
        .map(|drafted| drafted.attachment)
        .collect()
}

/// The chat a draft is for, whatever host it's on.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum DraftOf {
    Thread(ThreadId),
    /// A chat with no thread yet, of this worktree.
    NewChatOf(WorktreeId),
}

/// The drafts.
#[derive(Default)]
struct Drafts {
    /// None of them empty.
    kept: HashMap<DraftOf, Draft>,
    /// Where they're saved, if the app has a folder to save them in.
    file: KeptFile,
    /// Where what they attach is kept.
    attachments: Option<PathBuf>,
    /// The chats whose draft a composer has up.
    held: HashSet<DraftOf>,
}

impl Global for Drafts {}

/// Reads the drafts from the app's data folder, carried over with what `naming` names if they're
/// kept as the builds before kept them; tests keep theirs in memory.
pub(super) fn init(cx: &mut App, naming: &Naming<'_>, may: Blocking<'_>) {
    let folder = settings::data_dir()
        .filter(|_| !cfg!(test))
        .map(|data| data.join(FOLDER));
    let drafts = open(folder.as_deref(), naming, may);
    keep(drafts, cx);
}

/// The drafts are `drafts` from now on, written as the app quits.
fn keep(drafts: Drafts, cx: &mut App) {
    cx.set_global(drafts);
    kept_file::write_on_quit(cx, due);
}

/// The drafts kept in `folder`, carried over first with what `naming` names if they're kept as
/// the builds before kept them (`carry`), the files no draft attaches there gone.
fn open(folder: Option<&Path>, naming: &Naming<'_>, may: Blocking<'_>) -> Drafts {
    let path = folder.map(|folder| folder.join(FILE));
    let attachments = folder.map(|folder| folder.join(FILES));
    let carry = |value: &mut serde_json::Value| carry::carried(value, naming);
    let listed: Option<Vec<(DraftOf, Draft)>> =
        (path.as_deref()).and_then(|path| kept_file::read_carrying(path, carry, may));
    let kept: HashMap<DraftOf, Draft> = listed.unwrap_or_default().into_iter().collect();
    if let Some(folder) = &attachments {
        sweep(folder, &kept, may);
    }
    Drafts {
        kept,
        file: KeptFile::new(path),
        attachments,
        held: HashSet::new(),
    }
}

/// Removes every file of `folder` that none of `kept` attaches.
fn sweep(folder: &Path, kept: &HashMap<DraftOf, Draft>, _may: Blocking<'_>) {
    let Ok(listed) = fs::read_dir(folder) else {
        return;
    };
    let named: HashSet<&str> = (kept.values())
        .flat_map(|draft| &draft.attachments)
        .map(|drafted| drafted.attachment.file.as_str())
        .collect();
    for entry in listed.flatten() {
        let name = entry.file_name();
        if name.to_str().is_some_and(|name| named.contains(name)) {
            continue;
        }
        if let Err(error) = fs::remove_file(entry.path()) {
            log::warn!("a file no draft attaches, {}: {error}", entry.path().display());
        }
    }
}

/// Where to write the drafts, and their JSON, if a write is due, which then no longer is.
fn due(cx: &mut App) -> Option<(PathBuf, Vec<u8>)> {
    let drafts = cx.global_mut::<Drafts>();
    let path = drafts.file.take_due()?;
    let listed: Vec<(&DraftOf, &Draft)> = drafts.kept.iter().collect();
    Some((path, kept_file::encode(&listed)?))
}

/// Where what's attached to a message being written is kept.
pub(super) fn attachments_folder(cx: &App) -> Option<PathBuf> {
    cx.global::<Drafts>().attachments.clone()
}

/// What `of`'s draft attaches.
pub(super) fn attachments_of<'a>(of: &DraftOf, cx: &'a App) -> &'a [Drafted] {
    (cx.global::<Drafts>().kept.get(of)).map_or(&[], |draft| &draft.attachments)
}

/// Takes up `of`'s draft to write to, and says what's in it; `None` if another composer has it.
pub(super) fn take_up(of: &DraftOf, cx: &mut App) -> Option<Draft> {
    let drafts = cx.global_mut::<Drafts>();
    (drafts.held)
        .insert(of.clone())
        .then(|| drafts.kept.get(of).cloned().unwrap_or_default())
}

/// Stops writing to `of`'s draft, which stays as it is.
pub(super) fn put_down(of: &DraftOf, cx: &mut App) {
    cx.global_mut::<Drafts>().held.remove(of);
}

/// Stops writing to `of`'s draft, which is no more, what it attaches having gone elsewhere.
pub(super) fn give_up(of: &DraftOf, cx: &mut App) {
    write(of, Draft::default(), cx);
    put_down(of, cx);
}

/// `of`'s draft is now `draft`, if it's still up.
pub(super) fn write(of: &DraftOf, draft: Draft, cx: &mut App) {
    let drafts = cx.global_mut::<Drafts>();
    if !drafts.held.contains(of) {
        return;
    }
    let changed = if draft.text.is_empty() && draft.attachments.is_empty() {
        drafts.kept.remove(of).is_some()
    } else if drafts.kept.get(of) == Some(&draft) {
        false
    } else {
        drafts.kept.insert(of.clone(), draft);
        true
    };
    if changed {
        save(cx);
    }
}

/// A deleted thread takes its draft with it, and the files only that names.
pub(super) fn thread_removed(id: &ThreadId, cx: &mut App) {
    let of = DraftOf::Thread(id.clone());
    let drafts = cx.global_mut::<Drafts>();
    drafts.held.remove(&of);
    let Some(draft) = drafts.kept.remove(&of) else {
        return;
    };
    let folder = drafts.attachments.clone();
    attachments::forget(folder, own(draft.attachments), cx);
    save(cx);
}

fn save(cx: &mut App) {
    if cx.global_mut::<Drafts>().file.changed() {
        kept_file::write_later(cx, SAVE_DELAY, due);
    }
}

#[cfg(test)]
pub(super) fn kept(of: &DraftOf, cx: &App) -> Option<Draft> {
    cx.global::<Drafts>().kept.get(of).cloned()
}

/// From now on they're kept at `path`, as if the app had just started, with what they attach
/// where it was.
#[cfg(test)]
pub(super) fn open_at(path: &Path, cx: &mut App) {
    let attachments = attachments_folder(cx);
    let opened = blocking::in_test(|may| {
        let listed: Option<Vec<(DraftOf, Draft)>> = kept_file::read(path, may);
        let kept: HashMap<DraftOf, Draft> = listed.unwrap_or_default().into_iter().collect();
        if let Some(folder) = &attachments {
            sweep(folder, &kept, may);
        }
        Drafts {
            kept,
            file: KeptFile::new(Some(path.to_owned())),
            attachments,
            held: HashSet::new(),
        }
    });
    keep(opened, cx);
}

/// From now on what they attach is kept in `folder`.
#[cfg(test)]
pub(super) fn attach_into(folder: &Path, cx: &mut App) {
    cx.global_mut::<Drafts>().attachments = Some(folder.to_owned());
}
