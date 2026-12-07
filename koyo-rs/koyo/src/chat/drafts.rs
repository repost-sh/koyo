//! What's being written in each chat and isn't sent yet (`docs/chat.md` 5.2): a draft for each
//! thread, and one for the new chat of each folder, there again when the chat next opens, after a
//! restart too. They're kept on this client, in a folder of the app's data with the files they
//! attach (`docs/remote.md` 6.4), written a moment after a change, with what's typed meanwhile,
//! and on the way out (`kept_file`). A composer takes up its chat's draft to write to and is the
//! only one that does: two couldn't both own the files it attaches, which the draft keeps until
//! they're sent or taken away. A file no draft names as the app starts, one a message on its way
//! took when the app ended, goes then. Each host's chats have their own (`docs/remote.md` 6.1):
//! this machine's in the app's data, a member's under `hosts/<key>/` there, read as the member is
//! first followed, what's written meanwhile winning.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{App, Global};
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::model::Attachment;
use koyo_gateway_control::DeviceId;
use serde::{Deserialize, Serialize};

use super::attachments;
use crate::blocking::{self, Blocking};
use crate::kept_file::{self, KeptFile};
use crate::place::{HostId, WorktreeId};
use crate::settings;

pub mod carry;

const SAVE_DELAY: Duration = Duration::from_millis(300);
/// The folder of the app's data they're kept in.
const FOLDER: &str = "chat-drafts";
/// The folder of the app's data each member's are kept in, by its key, in a `FOLDER` there.
const HOSTS: &str = "hosts";
/// The file of that folder they're written to.
const FILE: &str = "drafts.json";
/// The folder in that one the files they attach are kept in.
const FILES: &str = "files";

/// What's been written and attached, and where the caret is in it, in bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Draft {
    pub(super) text: String,
    pub(super) cursor: usize,
    pub(super) attachments: Vec<Attachment>,
}

/// The chat a draft is for, of its host's.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum DraftOf {
    Thread(ThreadId),
    /// A chat with no thread yet, of this worktree.
    NewChatOf(WorktreeId),
}

/// A host's chat a draft is for.
pub(super) type Drafted = (HostId, DraftOf);

/// Every host's drafts, and where a member's are kept.
struct Drafts {
    by_host: HashMap<HostId, Store>,
    /// The app's data folder, if it has one.
    data: Option<PathBuf>,
}

/// One host's drafts.
#[derive(Default)]
struct Store {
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

pub(super) fn init(cx: &mut App, may: Blocking<'_>) {
    let data = settings::data_dir().filter(|_| !cfg!(test));
    let folder = data.as_ref().map(|data| data.join(FOLDER));
    cx.set_global(Drafts {
        by_host: HashMap::new(),
        data,
    });
    let store = open(folder.as_deref(), may);
    keep(HostId::This, store, cx);
}

/// `host`'s drafts are `store` from now on, written as the app quits.
fn keep(host: HostId, store: Store, cx: &mut App) {
    cx.global_mut::<Drafts>().by_host.insert(host, store);
    kept_file::write_on_quit(cx, move |cx| due(host, cx));
}

/// The drafts kept in `folder`, the files no draft attaches there gone.
fn open(folder: Option<&Path>, may: Blocking<'_>) -> Store {
    let path = folder.map(|folder| folder.join(FILE));
    let attachments = folder.map(|folder| folder.join(FILES));
    let listed: Option<Vec<(DraftOf, Draft)>> =
        (path.as_deref()).and_then(|path| kept_file::read(path, may));
    let kept: HashMap<DraftOf, Draft> = listed.unwrap_or_default().into_iter().collect();
    if let Some(folder) = &attachments {
        sweep(folder, &kept, may);
    }
    Store {
        kept,
        file: KeptFile::new(path),
        attachments,
        held: HashSet::new(),
    }
}

/// Keeps the drafts of the member `key`'s chats from now on: none until those it kept are read,
/// which then join what's written meanwhile.
pub(super) fn follow_member(key: DeviceId, cx: &mut App) {
    let host = HostId::Member(key);
    let drafts = cx.global::<Drafts>();
    if drafts.by_host.contains_key(&host) {
        return;
    }
    let folder = (drafts.data.as_ref())
        .map(|data| data.join(HOSTS).join(key.to_string()).join(FOLDER));
    let store = Store {
        file: KeptFile::new(folder.as_ref().map(|folder| folder.join(FILE))),
        attachments: folder.as_ref().map(|folder| folder.join(FILES)),
        ..Store::default()
    };
    keep(host, store, cx);
    let Some(folder) = folder else {
        return;
    };
    let read = blocking::spawn(cx.background_executor(), move |may| open(Some(&folder), may));
    cx.spawn(async move |cx| {
        let read = read.await;
        cx.update(|cx| {
            if let Some(store) = cx.global_mut::<Drafts>().by_host.get_mut(&host) {
                for (of, draft) in read.kept {
                    store.kept.entry(of).or_insert(draft);
                }
            }
        });
    })
    .detach();
}

/// Removes every file of `folder` that none of `kept` attaches.
fn sweep(folder: &Path, kept: &HashMap<DraftOf, Draft>, _may: Blocking<'_>) {
    let Ok(listed) = fs::read_dir(folder) else {
        return;
    };
    let named: HashSet<&str> = (kept.values())
        .flat_map(|draft| &draft.attachments)
        .map(|attachment| attachment.file.as_str())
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

/// Where to write `host`'s drafts, and their JSON, if a write is due, which then no longer is.
fn due(host: HostId, cx: &mut App) -> Option<(PathBuf, Vec<u8>)> {
    let store = cx.global_mut::<Drafts>().by_host.get_mut(&host)?;
    let path = store.file.take_due()?;
    let listed: Vec<(&DraftOf, &Draft)> = store.kept.iter().collect();
    Some((path, kept_file::encode(&listed)?))
}

fn store<'a>(host: &HostId, cx: &'a App) -> Option<&'a Store> {
    cx.global::<Drafts>().by_host.get(host)
}

fn store_mut<'a>(host: &HostId, cx: &'a mut App) -> Option<&'a mut Store> {
    cx.global_mut::<Drafts>().by_host.get_mut(host)
}

/// Where what's attached to a message being written to `host` is kept.
pub(super) fn attachments_folder(host: &HostId, cx: &App) -> Option<PathBuf> {
    store(host, cx)?.attachments.clone()
}

/// What `of`'s draft attaches.
pub(super) fn attachments_of<'a>((host, of): &Drafted, cx: &'a App) -> &'a [Attachment] {
    (store(host, cx).and_then(|store| store.kept.get(of)))
        .map_or(&[], |draft| &draft.attachments)
}

/// Takes up `of`'s draft to write to, and says what's in it; `None` if another composer has it.
pub(super) fn take_up((host, of): &Drafted, cx: &mut App) -> Option<Draft> {
    let store = store_mut(host, cx)?;
    (store.held)
        .insert(of.clone())
        .then(|| store.kept.get(of).cloned().unwrap_or_default())
}

/// Stops writing to `of`'s draft, which stays as it is.
pub(super) fn put_down((host, of): &Drafted, cx: &mut App) {
    if let Some(store) = store_mut(host, cx) {
        store.held.remove(of);
    }
}

/// Stops writing to `of`'s draft, which is no more, what it attaches having gone elsewhere.
pub(super) fn give_up(of: &Drafted, cx: &mut App) {
    write(of, Draft::default(), cx);
    put_down(of, cx);
}

/// `of`'s draft is now `draft`, if it's still up.
pub(super) fn write((host, of): &Drafted, draft: Draft, cx: &mut App) {
    let Some(store) = store_mut(host, cx).filter(|store| store.held.contains(of)) else {
        return;
    };
    let changed = if draft.text.is_empty() && draft.attachments.is_empty() {
        store.kept.remove(of).is_some()
    } else if store.kept.get(of) == Some(&draft) {
        false
    } else {
        store.kept.insert(of.clone(), draft);
        true
    };
    if changed {
        save(*host, cx);
    }
}

/// `host`'s deleted thread takes its draft with it, and the files only that names.
pub(super) fn thread_removed(host: HostId, id: &ThreadId, cx: &mut App) {
    let of = DraftOf::Thread(id.clone());
    let Some(store) = store_mut(&host, cx) else {
        return;
    };
    store.held.remove(&of);
    let Some(draft) = store.kept.remove(&of) else {
        return;
    };
    let folder = store.attachments.clone();
    attachments::forget(folder, draft.attachments, cx);
    save(host, cx);
}

fn save(host: HostId, cx: &mut App) {
    if store_mut(&host, cx).is_some_and(|store| store.file.changed()) {
        kept_file::write_later(cx, SAVE_DELAY, move |cx| due(host, cx));
    }
}

#[cfg(test)]
pub(super) fn kept((host, of): &Drafted, cx: &App) -> Option<Draft> {
    store(host, cx)?.kept.get(of).cloned()
}

/// From now on they're kept at `path`, as if the app had just started, with what they attach
/// where it was.
#[cfg(test)]
pub(super) fn open_at(path: &Path, cx: &mut App) {
    let attachments = attachments_folder(&HostId::This, cx);
    let opened = blocking::in_test(|may| {
        let listed: Option<Vec<(DraftOf, Draft)>> = kept_file::read(path, may);
        let kept: HashMap<DraftOf, Draft> = listed.unwrap_or_default().into_iter().collect();
        if let Some(folder) = &attachments {
            sweep(folder, &kept, may);
        }
        Store {
            kept,
            file: KeptFile::new(Some(path.to_owned())),
            attachments,
            held: HashSet::new(),
        }
    });
    keep(HostId::This, opened, cx);
}

/// From now on what they attach is kept in `folder`.
#[cfg(test)]
pub(super) fn attach_into(folder: &Path, cx: &mut App) {
    if let Some(store) = store_mut(&HostId::This, cx) {
        store.attachments = Some(folder.to_owned());
    }
}
