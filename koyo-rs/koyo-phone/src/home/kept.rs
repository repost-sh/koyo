//! What the home took of each host, kept in the phone's folder as `home.json` (`taken`), so a
//! phone that starts while its hosts can't be reached shows the home they made at once: written
//! once the home is handed on, whole, as the phone keeps its pool (`koyo_pool_api::kept`), on a
//! thread of its own that lets the changes after it gather for a while ([`GATHERED`]), as they
//! come many times a minute while agents work, and then writes once what the home took by then; at
//! once as the phone stops, and as a host leaves the pool, so nothing of it stays; read on the
//! phone's own thread as it starts, before its hosts are called and the home is made, when what the
//! home takes of each host starts from it. A file written by another build of the phone, or in
//! another format, is never read: it's removed, and the phone starts from nothing. Forgetting its
//! pool, the phone forgets it too, at once and for good: nothing is written after.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Sender, bounded};
use koyo_pool_api::{Build, DeviceId, kept};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use super::taken::Taken;
use crate::layouts::Listed as Tabs;
use crate::lists;
use crate::projects::{Listed, Project};
use crate::shared::Shared;
use crate::spaces::Sidebar;
use crate::update::{ListedTerminal, ListedThread};

/// The format the file is in, which a file in another isn't read in.
const FORMAT: u32 = 2;

/// How long the changes to what the home took gather, from the first, before they're written.
const GATHERED: Duration = Duration::from_secs(3);

/// What the file holds: its format, the build of the phone that wrote it, what the home took of
/// each host, and the pool's list as it was last given.
#[derive(Serialize, Deserialize)]
pub struct Cache {
    format: u32,
    build: Build,
    hosts: Vec<Cached>,
    shown: Vec<Project>,
}

/// What the home took of a host, by its key: each part as the host answered it last, none of a
/// part it never answered.
#[derive(Serialize, Deserialize)]
pub struct Cached {
    pub key: DeviceId,
    pub projects: Option<Listed>,
    pub threads: Option<Vec<Arc<ListedThread>>>,
    pub terminals: Option<Vec<Arc<ListedTerminal>>>,
    pub tabs: Option<Tabs>,
    pub sidebar: Option<Sidebar>,
}

impl Cache {
    /// What the home took of `hosts`, and the pool's list as last given, `shown`, by the phone of
    /// the build `build`.
    pub fn new(build: Build, hosts: Vec<Cached>, shown: Vec<Project>) -> Cache {
        Cache {
            format: FORMAT,
            build,
            hosts,
            shown,
        }
    }

    /// What it holds of each host, and the pool's list.
    pub fn into_parts(self) -> (Vec<Cached>, Vec<Project>) {
        (self.hosts, self.shown)
    }
}

/// What's to be done to the file next, the more pressing after.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Saving {
    /// Written as the home took it, once the changes to it gathered.
    Gather,
    /// Written at once, as a host left the pool.
    Write,
    /// Removed at once, as the phone forgot its pool.
    Forget,
}

/// What the writer is handed: what's to be done to the file next, whether the phone forgot its
/// pool, and what wakes it.
#[derive(Default)]
pub struct Writing {
    next: Mutex<Next>,
    wake: Mutex<Option<Sender<()>>>,
}

/// What's to be done to the file next, and whether the phone forgot its pool, when nothing more
/// is written.
#[derive(Default)]
struct Next {
    saving: Option<Saving>,
    forgotten: bool,
}

impl Writing {
    /// Has `saving` done next, or what's still to be done where that's more pressing; nothing
    /// written once the phone forgot its pool.
    pub fn write(&self, saving: Saving) {
        let mut next = self.next.lock();
        if next.forgotten {
            return;
        }
        next.forgotten = saving == Saving::Forget;
        next.saving = next.saving.max(Some(saving));
        drop(next);
        if let Some(wake) = self.wake.lock().as_ref() {
            let _ = wake.try_send(());
        }
    }

    /// Whether what's to be done next waits for the changes to gather.
    fn gathers(&self) -> bool {
        self.next.lock().saving == Some(Saving::Gather)
    }
}

/// The writer's thread, which ends once it's let go of, having done the last it was handed.
pub struct Writer(Option<JoinHandle<()>>);

impl Writer {
    /// Lets the writer of `shared` go, and waits for it to do the last it was handed.
    pub fn finish(mut self, shared: &Shared) {
        shared.home.writer.wake.lock().take();
        if let Some(thread) = self.0.take() {
            let _ = thread.join();
        }
    }
}

/// Where the home is kept in `folder`.
fn file(folder: &Path) -> PathBuf {
    folder.join("home.json")
}

/// Starts the writer of what the home took, into `shared`'s folder.
pub fn write_on(shared: &Arc<Shared>) -> io::Result<Writer> {
    let (wake, woken) = bounded(1);
    *shared.home.writer.wake.lock() = Some(wake);
    let writing = Arc::downgrade(shared);
    let path = file(&shared.config.folder);
    let thread = std::thread::Builder::new()
        .name("phone-home-kept".into())
        .spawn(move || {
            while woken.recv().is_ok() {
                let gathered = Instant::now() + GATHERED;
                while gathers(&writing) && woken.recv_deadline(gathered).is_ok() {}
                save(&writing, &path);
            }
            save(&writing, &path);
        })?;
    Ok(Writer(Some(thread)))
}

/// Whether what's to be done to `writing`'s file next waits for the changes to gather.
fn gathers(writing: &Weak<Shared>) -> bool {
    writing.upgrade().is_some_and(|shared| shared.home.writer.gathers())
}

/// Does what was handed to the writer last to the file at `path`: writes what the home took now.
fn save(writing: &Weak<Shared>, path: &Path) {
    let Some(shared) = writing.upgrade() else {
        return;
    };
    let next = shared.home.writer.next.lock().saving.take();
    let done = match next {
        Some(Saving::Gather | Saving::Write) => {
            let cache = shared.home.taken.lock().cache(&shared.config.build);
            kept::save(path, &cache)
        }
        Some(Saving::Forget) => kept::remove(path),
        None => Ok(()),
    };
    if let Err(error) = done {
        log::warn!("couldn't keep the home in {}: {error}", path.display());
    }
}

/// Starts what the home takes of each host from what `shared`'s folder keeps, when it was written
/// by this build of the phone in this format, the listings of this run numbered after those it
/// kept; removes a file written by another, or that doesn't read. Read before the phone's hosts
/// are called, on the phone's own thread.
pub fn load(shared: &Shared) {
    let path = file(&shared.config.folder);
    match read(&path, &shared.config.build) {
        Ok(Some(cache)) => {
            let taken = Taken::of_cache(cache);
            lists::number_from(shared, taken.newest());
            *shared.home.taken.lock() = taken;
            shared.feed.changed();
        }
        Ok(None) => {}
        Err(error) => {
            log::info!("the home kept in {} isn't read: {error}", path.display());
            if let Err(error) = kept::remove(&path) {
                log::warn!("couldn't remove {}: {error}", path.display());
            }
        }
    }
}

/// What the file at `path` holds, written by the phone of `build`; none with no file.
fn read(path: &Path, build: &Build) -> io::Result<Option<Cache>> {
    let Some(cache) = kept::load::<Option<Cache>>(path)? else {
        return Ok(None);
    };
    if cache.format != FORMAT || cache.build != *build {
        let other = format!("written in format {} by build {:?}", cache.format, cache.build);
        return Err(io::Error::new(ErrorKind::InvalidData, other));
    }
    Ok(Some(cache))
}

/// Forgets the home kept in `shared`'s folder: the phone forgot its pool.
pub fn forget_kept(shared: &Shared) {
    shared.home.writer.write(Saving::Forget);
}

#[cfg(test)]
mod tests;
