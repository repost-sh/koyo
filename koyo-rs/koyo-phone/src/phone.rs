//! The phone as the app holds it: started with its key's seed, a folder and what to hand its
//! state to; then asked to join, remove a device, or reach a host's service; stopped when
//! dropped.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use koyo_pool_api::{
    Build, Description, DeviceId, Entry, JoinCode, KeyPair, Name, Pool, Signer as _, System, pool_file,
};
use koyo_rpc::tls::Identity;

use crate::error::PhoneError;
use crate::feed;
use crate::home;
use crate::host;
use crate::joining;
use crate::request::{self, Answer, Request};
use crate::saved;
use crate::shared::Shared;
use crate::state::State;
use crate::update::Update;

/// How long the phone waits to dial a host again once a dial of it failed: one heartbeat, then
/// twice as long each time the host can't be reached (`host`). It's short, as iOS lets the phone
/// run only while the person looks at it.
pub const HEARTBEAT: Duration = Duration::from_secs(1);

/// How often the phone asks a host's connection for a sign of life while it hears nothing on it
/// ([`koyo_rpc::channel::silence`]): with none for five of these, the host is out of reach. A ping
/// each second costs next to nothing, as the phone runs only while the person looks at it.
pub const BEAT: Duration = Duration::from_secs(1);

/// What a phone is told when it starts, its key's seed aside.
#[derive(Clone, Debug)]
pub struct Config {
    /// Where it keeps its own state: the last pool it read.
    pub folder: PathBuf,
    /// The name it gives itself, shown on every device.
    pub name: Name,
    /// The build it came with: its release, and the commit it was built from, which the app's
    /// Info.plist says as `script/phone` wrote it there. It is what the phone says it runs in its
    /// entry of the pool.
    pub build: Build,
    /// How long it waits to dial a host again once a dial of it failed: [`HEARTBEAT`], unless a
    /// test sets less.
    pub heartbeat: Duration,
    /// How often it asks a connection that's silent for a sign of life: [`BEAT`], unless a test sets
    /// another.
    pub beat: Duration,
}

impl Config {
    pub fn new(folder: PathBuf, name: Name, build: Build) -> Config {
        Config {
            folder,
            name,
            build,
            heartbeat: HEARTBEAT,
            beat: BEAT,
        }
    }
}

/// One of the person's devices, a phone. Dropped, it stops: its connections close and its
/// threads end.
pub struct Phone {
    shared: Arc<Shared>,
    /// Never sent on: dropped as the phone stops, which every wait of its threads ends on.
    stop: Option<Sender<()>>,
    /// The thread that hands the updates on, waited for as the phone stops.
    feed: Option<JoinHandle<()>>,
    /// The thread that keeps the home in the phone's folder, waited for as the phone stops, once
    /// the feed handed on its last.
    writer: Option<home::Writer>,
}

impl Phone {
    /// Starts the phone whose key `seed` makes, with what `config` says, and, on its own thread,
    /// reads the home its folder keeps and dials every host of the pool its folder keeps. `changed` is handed the phone's state now, again each time
    /// it changes, and every other update as it comes, from a thread of the phone's.
    pub fn start(
        seed: &[u8; 32],
        config: Config,
        changed: impl FnMut(&Update) + Send + 'static,
    ) -> io::Result<Phone> {
        let key = KeyPair::from_seed(seed)?;
        let identity = Identity::from_pkcs8(key.pkcs8())?;
        fs::create_dir_all(&config.folder)?;
        let pool = match pool_file::load(&saved::file(&config.folder))? {
            pool_file::Kept::Pool(pool) => pool,
            pool_file::Kept::Earlier(aside) => {
                log::warn!(
                    "the pool's file is from before entries signed their build, so this phone \
                     left that pool and starts in none, to join it again; the file is kept as {}",
                    aside.display()
                );
                Pool::default()
            }
        };
        let description = Description {
            name: config.name.clone(),
            address: None,
            system: System::THIS,
            build: config.build.clone(),
        };
        let own = Entry::renewed(&key, description, pool.entry(&key.device()));
        let (stop_sender, stop) = bounded(0);
        let shared = Shared::new((key, identity), config, own, pool, stop);
        let writer = home::write_on(&shared)?;
        let feed = std::thread::Builder::new()
            .name("phone-feed".into())
            .spawn({
                let shared = Arc::clone(&shared);
                move || {
                    home::load(&shared);
                    for host in shared.hosts() {
                        host::keep(&shared, host);
                    }
                    feed::run(&shared, changed);
                }
            })?;
        shared.feed.changed();
        Ok(Phone {
            shared,
            stop: Some(stop_sender),
            feed: Some(feed),
            writer: Some(writer),
        })
    }

    /// This phone's key, its id.
    pub fn device(&self) -> DeviceId {
        self.shared.device()
    }

    pub fn state(&self) -> State {
        self.shared.state()
    }

    /// Does what `request` asks: blocks until it's done, so the app calls it off its main
    /// thread.
    pub fn request(&self, request: Request) -> Result<Answer, PhoneError> {
        request::handle(self, &self.shared, request)
    }

    /// Joins the pool of the host that showed `code`: dials its address, proves the code to it
    /// by SPAKE2 with this phone's key, then takes in its pool, the host's key pinned from then
    /// on. Every other host of the pool is dialed from there. From inside another pool too, under
    /// the same key: the host adds it, and this phone's list is then that host's pool alone. A
    /// phone that was a member already takes the host's pool in as any it hears, under the same
    /// count of its joins.
    pub fn join(&self, code: &JoinCode) -> Result<(), PhoneError> {
        let (host, joined) = joining::join(&self.shared, code)?;
        if joined.joined {
            self.shared.joined(host, &joined.pool);
        } else {
            self.shared.merge(&joined.pool);
            host::keep(&self.shared, host);
        }
        Ok(())
    }

    /// Removes `device` from the pool for good. Another device is removed through a host this
    /// phone is connected to: any host but `device`, when another is connected. This phone
    /// leaves, which nothing stops.
    pub fn remove(&self, device: DeviceId) -> Result<(), PhoneError> {
        if device == self.device() {
            self.leave();
            return Ok(());
        }
        let (host, up) = (self.shared.connections.through(device)).ok_or(PhoneError::NoHost)?;
        let pool = host::remove(host, &up, device)?;
        self.shared.merge(&pool);
        Ok(())
    }

    /// This phone leaves the pool for good. A host it is connected to, when one is, is asked to
    /// remove it, which tells the pool; a gateway ends the connections of a device it removes,
    /// so no answer may come. Then, whatever came of asking, this phone forgets its pool and
    /// stands removed, and the app forgets its key. Hosts that weren't told list it until one of
    /// them removes it.
    fn leave(&self) {
        let me = self.device();
        if let Some((host, up)) = self.shared.connections.through(me)
            && let Err(error) = host::remove(host, &up, me)
        {
            log::debug!("{host} after this phone asked to leave: {error}");
        }
        self.shared.removed();
    }
}

/// Stopping, the phone closes its connections and ends its threads, and returns once its
/// feed has handed on its last update, and the home it handed on last is kept: nothing is handed
/// on after. Dropped on the feed's own thread, as from within what it hands updates to, it doesn't
/// wait for itself.
impl Drop for Phone {
    fn drop(&mut self) {
        self.shared.stop();
        drop(self.stop.take());
        if let Some(feed) = self.feed.take()
            && feed.thread().id() != std::thread::current().id()
        {
            let _ = feed.join();
        }
        if let Some(writer) = self.writer.take() {
            writer.finish(&self.shared);
        }
    }
}
