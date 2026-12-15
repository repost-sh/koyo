//! The phone as the app holds it: started with its key's seed, a folder and what to hand its
//! state to; then asked to join, remove a device, or reach a host's service; stopped when
//! dropped.

use std::fs;
use std::io;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use koyo_pool_api::{
    Admission, Ask, Build, Description, DeviceId, Entry, HEARTBEAT, Intent, JoinCode, KeyPair,
    Name, Pool, Service, Signer as _, System, kept,
};

use crate::calls;
use crate::error::PhoneError;
use crate::feed;
use crate::links;
use crate::request::{self, Answer, Request};
use crate::saved;
use crate::shared::Shared;
use crate::state::State;
use crate::update::Update;

/// What a phone is told when it starts, its key's seed aside.
#[derive(Clone, Debug)]
pub struct Config {
    /// Where it keeps its own state: the last pool it read.
    pub folder: PathBuf,
    /// The name it gives itself, shown on every device.
    pub name: Name,
    /// The build it came with: its release, said in every hello, and the commit it was built
    /// from, which the app's Info.plist says as `script/phone` wrote it there. With the release it
    /// is what the phone says it runs in its entry of the pool.
    pub build: Build,
    /// How often it beats on each control connection: the wire's [`HEARTBEAT`], unless the
    /// hosts it calls are told another, as a test's are.
    pub heartbeat: Duration,
}

impl Config {
    pub fn new(folder: PathBuf, name: Name, build: Build) -> Config {
        Config {
            folder,
            name,
            build,
            heartbeat: HEARTBEAT,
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
}

impl Phone {
    /// Starts the phone whose key `seed` makes, with what `config` says, and calls every host
    /// of the pool its folder keeps. `changed` is handed the phone's state now, again each time
    /// it changes, and every other update as it comes, from a thread of the phone's.
    pub fn start(
        seed: &[u8; 32],
        config: Config,
        changed: impl FnMut(&Update) + Send + 'static,
    ) -> io::Result<Phone> {
        let key = KeyPair::from_seed(seed)?;
        fs::create_dir_all(&config.folder)?;
        let pool: Pool = kept::load(&saved::file(&config.folder))?;
        let description = Description {
            name: config.name.clone(),
            address: None,
            system: System::THIS,
            build: config.build.clone(),
        };
        let own = Entry::renewed(&key, description, pool.entry(&key.device()));
        let (stop_sender, stop) = bounded(0);
        let shared = Shared::new(key, config, own, pool, stop);
        let feed = std::thread::Builder::new()
            .name("phone-feed".into())
            .spawn({
                let shared = Arc::clone(&shared);
                move || feed::run(&shared, changed)
            })?;
        spawn("phone-heartbeat", {
            let shared = Arc::clone(&shared);
            move || links::beat(&shared)
        })?;
        shared.feed.changed();
        for host in shared.hosts() {
            links::keep(&shared, host, None);
        }
        Ok(Phone {
            shared,
            stop: Some(stop_sender),
            feed: Some(feed),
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

    /// Joins the pool of the host that showed `code`: calls it, proves this phone's key and
    /// presents the code, then takes in its pool. Every other host of the pool is called from
    /// there. From inside another pool too, under the same key: the host adds it, and this
    /// phone's list is then that host's pool alone.
    ///
    /// The connection the call opened is the control connection to that host only when the
    /// code made this phone a member, as the gateway rules it (`koyo-gateway`'s `links`): a
    /// phone that was a member already gets its verdict and the host ends that connection,
    /// leaving the link the two have as it was, so the keeper is told of none.
    pub fn join(&self, code: &JoinCode) -> Result<(), PhoneError> {
        let (stream, dialed) = calls::call(
            &self.shared,
            code.address,
            Intent::Control {
                keeps_records: false,
            },
            None,
            Some(code.secret),
        )?;
        match dialed.admission {
            Admission::Joined(pool) => self.shared.joined(dialed.host, &pool, Some(stream)),
            admission @ Admission::Member(_) => {
                links::keep(&self.shared, dialed.host, None);
                self.shared.take_in(dialed.host, admission);
            }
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
        let (_, link) = (self.shared.links.through(device)).ok_or(PhoneError::NoHost)?;
        let pool = links::ask(&self.shared, &link, Ask::Remove(device))?;
        self.shared.merge(&pool);
        Ok(())
    }

    /// This phone leaves the pool for good. A host it is connected to, when one is, is asked to
    /// remove it, which tells the pool; a gateway closes the connections of a device it removes
    /// before it answers, so no answer comes. Then, whatever came of asking, this phone forgets
    /// its pool and stands removed, and the app forgets its key. Hosts that weren't told list
    /// it until one of them removes it.
    fn leave(&self) {
        let me = self.device();
        if let Some((host, link)) = self.shared.links.through(me)
            && let Err(error) = links::ask(&self.shared, &link, Ask::Remove(me))
        {
            log::debug!("{host} after this phone asked to leave: {error}");
        }
        self.shared.removed();
    }

    /// A connection to `service` on `host`, a host of the pool: once the host admits this phone,
    /// the stream speaks the service's own protocol.
    pub fn open(&self, host: DeviceId, service: Service) -> Result<TcpStream, PhoneError> {
        calls::reach(&self.shared, host, Intent::Service(service))
    }
}

/// Stopping, the phone closes its connections and ends its threads, and returns once its
/// feed has handed on its last update: nothing is handed on after. Dropped on the feed's own
/// thread, as from within what it hands updates to, it doesn't wait for itself.
impl Drop for Phone {
    fn drop(&mut self) {
        self.shared.stop();
        drop(self.stop.take());
        if let Some(feed) = self.feed.take()
            && feed.thread().id() != std::thread::current().id()
        {
            let _ = feed.join();
        }
    }
}

fn spawn(name: &str, body: impl FnOnce() + Send + 'static) -> io::Result<()> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(body)
        .map(drop)
}
