//! What the phone keeps followed: of each host whose home is followed, each part it's made of
//! (`home::Part`), its projects and the worktrees of each, its chats and its terminals (`lists`),
//! and of a Mac every worktree's tabs (`layouts`) and its spaces (`spaces`); the threads the app has
//! open on a host (`chats`); and once the app asks for it, a Mac's settings, its look and its
//! accounts (`macs`), and of any host, a worktree's checkout (`checkouts`). Each has a keeper, a
//! thread of its own. A list, of a host or of the threads open there, is asked for, and its service
//! says each change to it unasked (`services`); anything else is a stream, which the keeper hands on
//! as it is now and each time it changes. Once for each connection to its host it can't be followed
//! on, the keeper says that it can't be: a Mac's settings and a checkout as none, and of a part of
//! the home only that it said all it will there, what it said last staying (`home`); a Mac's look
//! and its accounts stay as it said them last too, and nothing is said of them. Then it's followed
//! again after a heartbeat, and twice as long each time that fails on the
//! same connection, up to the longest the phone waits to dial a host, a list only while its host is
//! connected; and at once when its host's connection is up again, its service is reached again, its
//! host says its app started, or a session with that app opens; until it's let go, or the phone
//! stops. What it hands on is of the connection it was asked on, and of a Mac's app the session it
//! was asked in, as the home takes a host's answers by (`home`): one asked with no connection up, or
//! on one that ended since, is followed again on the connection up now as soon as it's woken. One
//! that failed as another connection took the place of the one it was asked on is asked for on that
//! one at once, and whoever waits for it is told what that comes to alone.

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded, select};
use koyo_pool_api::DeviceId;
use koyo_workspace_api::WorktreeId;
use parking_lot::Mutex;

use crate::error::PhoneError;
use crate::home::{self, Part};
use crate::host::LONGEST_WAIT;
use crate::shared::Shared;
use crate::spaces::{self, Sidebar};
use crate::update::Update;
use crate::{chats, checkouts, layouts, lists, macs};

/// What's followed, each with its keeper.
#[derive(Default)]
pub struct Follows {
    followed: Mutex<HashMap<Followed, Keeper>>,
}

/// How a keeper is told of what it follows: what wakes it, and who waits for what asking comes to
/// next.
struct Keeper {
    wake: Sender<()>,
    asked: Vec<Sender<Result<(), PhoneError>>>,
}

/// One thing followed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Followed {
    /// A part of a host's home.
    Part(DeviceId, Part),
    /// The threads the app has open on a host, each from where it was.
    OpenThreads(DeviceId),
    /// What new branches go under on the Mac `host`.
    Settings(DeviceId),
    /// How terminals look on the Mac `host`.
    Look(DeviceId),
    /// The accounts of the Mac `host`.
    Accounts(DeviceId),
    /// The checkout of the worktree `worktree`, by its id, on `host`.
    Checkout { host: DeviceId, worktree: WorktreeId },
}

/// What a follow hands on, of each state it reads and once it can't be followed: an update, or
/// what the phone takes in first.
#[derive(Clone, PartialEq)]
pub enum Handed {
    /// An update, which the app is told.
    Update(Update),
    /// The tabs of every worktree the Mac `mac`'s app lists, which each worktree's layout is
    /// made of.
    Tabs {
        mac: DeviceId,
        listed: layouts::Listed,
    },
    /// The spaces of the Mac `mac`'s sidebar, which the home is listed in.
    Spaces { mac: DeviceId, sidebar: Sidebar },
    /// That `part` of `host`'s home can't be followed, or said nothing the phone reads: it said
    /// all it will, and what it said last stays.
    Unheard { host: DeviceId, part: Part },
}

impl Handed {
    /// Hands it on, as asked on its host's connection numbered `on`, none while none was up, in
    /// the session with its app numbered `app`.
    pub fn hand(self, phone: &Shared, on: Option<u64>, app: u64) {
        match self {
            Handed::Update(update) => phone.feed.update(update),
            Handed::Tabs { mac, listed } => layouts::took(phone, mac, listed, (on, app)),
            Handed::Spaces { mac, sidebar } => spaces::took(phone, mac, sidebar, (on, app)),
            Handed::Unheard { host, part } => home::heard_on(phone, host, part, on, app),
        }
    }
}

/// How a follow's handing on came to an end.
pub enum Over {
    /// Its stream ended: it can't be followed now.
    Ended,
    /// It's to be asked for again at once: its host's connection is another than the one it was
    /// asked on, or its keeper was woken for a list.
    Again,
    /// It was let go, or the phone stopped.
    Stopped,
}

/// A follow under way.
pub trait Watching: Send {
    /// Hands on what's `followed` as it is now, then again each time it changes and each time
    /// its keeper is `woken`, all of it as asked on its host's connection numbered `on`, until its
    /// stream ends, its keeper is woken with another connection up, or it's let go.
    fn hand_on(
        &self,
        phone: &Shared,
        followed: &Followed,
        woken: &Receiver<()>,
        on: Option<u64>,
    ) -> Over;
}

/// A list its host answered, or the threads open there: its service says each change to it unasked
/// (`services`), so nothing more is handed on until its keeper is woken, when it's asked for again.
struct Listed;

impl Watching for Listed {
    fn hand_on(
        &self,
        phone: &Shared,
        followed: &Followed,
        woken: &Receiver<()>,
        on: Option<u64>,
    ) -> Over {
        if let Followed::Part(host, part) = followed {
            home::heard_on(phone, *host, *part, on, 0);
        }
        select! {
            recv(woken) -> _ => Over::Again,
            recv(phone.stop) -> _ => Over::Stopped,
        }
    }
}

/// Follows `followed` from now on, on a keeper of its own; one followed already hands on what it
/// is now again.
pub fn follow(shared: &Arc<Shared>, followed: &Followed) -> Result<(), PhoneError> {
    keep_followed(shared, followed, None)
}

/// Follows the list `followed` from now on, on a keeper of its own, asking for it now, again when
/// it's followed already: what that comes to (`answered`).
pub fn ask(
    shared: &Arc<Shared>,
    followed: &Followed,
) -> Result<Receiver<Result<(), PhoneError>>, PhoneError> {
    let (tell, told) = bounded(1);
    keep_followed(shared, followed, Some(tell)).map(|()| told)
}

/// Waits for what asking for a list (`ask`) comes to, `told`.
pub fn answered(
    shared: &Shared,
    told: &Receiver<Result<(), PhoneError>>,
) -> Result<(), PhoneError> {
    let stopped = || Err(PhoneError::Failed("following it stopped".to_owned()));
    select! {
        recv(told) -> told => told.unwrap_or_else(|_| stopped()),
        recv(shared.stop) -> _ => stopped(),
    }
}

/// Wakes the keeper of `followed`, or starts one, and has it tell `asked` what asking comes to.
fn keep_followed(
    shared: &Arc<Shared>,
    followed: &Followed,
    asked: Option<Sender<Result<(), PhoneError>>>,
) -> Result<(), PhoneError> {
    shared.address_of(followed.host())?;
    let mut held = shared.follows.followed.lock();
    if let Some(keeper) = held.get_mut(followed) {
        keeper.asked.extend(asked);
        let _ = keeper.wake.try_send(());
        return Ok(());
    }
    let (wake, woken) = bounded(1);
    let asked = asked.into_iter().collect();
    held.insert(followed.clone(), Keeper { wake, asked });
    drop(held);
    let keeping = Arc::downgrade(shared);
    let kept = followed.clone();
    let spawned = std::thread::Builder::new()
        .name("phone-follow".into())
        .spawn(move || keep(&keeping, &kept, &woken));
    spawned.map(drop).map_err(|error| {
        shared.follows.followed.lock().remove(followed);
        PhoneError::Failed(error.to_string())
    })
}

/// Lets go of `followed`: nothing more of it is handed on.
pub fn leave(shared: &Shared, followed: &Followed) {
    if let Some(keeper) = shared.follows.followed.lock().remove(followed) {
        let _ = keeper.wake.try_send(());
    }
}

/// Lets go of everything followed of `host`: it was removed.
pub fn leave_host(shared: &Shared, host: DeviceId) {
    let mut followed = shared.follows.followed.lock();
    for (_, keeper) in followed.extract_if(|followed, _| followed.host() == host) {
        let _ = keeper.wake.try_send(());
    }
}

/// Follows everything followed that `which` names again at once where it isn't now, or isn't on its
/// host's connection up now, asks for its lists again, and hands the rest on again.
pub fn wake(shared: &Shared, which: impl Fn(&Followed) -> bool) {
    let followed = shared.follows.followed.lock();
    for (_, keeper) in followed.iter().filter(|(followed, _)| which(followed)) {
        let _ = keeper.wake.try_send(());
    }
}

/// `host`'s app started, or a session with it opened: what's followed of the app is followed again
/// at once (`wake`).
pub fn wake_app(shared: &Shared, host: DeviceId) {
    wake(shared, |followed| followed.host() == host && followed.of_app());
}

/// The service that says `part` of `host`'s home was lost, or is reached again: the part is asked
/// for again, if it's followed (`wake`).
pub fn wake_part(shared: &Shared, host: DeviceId, part: Part) {
    wake(shared, |followed| *followed == Followed::Part(host, part));
}

/// Keeps `followed` followed, handing on each state, and that it can't be followed once for each
/// connection to its host, and each session with its app, it can't be followed on, until it's let
/// go or the phone stops.
fn keep(shared: &Weak<Shared>, followed: &Followed, woken: &Receiver<()>) {
    let mut wait = Duration::ZERO;
    let mut failed: Option<(Option<u64>, u64)> = None;
    loop {
        let Some(phone) = shared.upgrade() else {
            return;
        };
        if !phone.follows.follows(followed) || phone.is_stopped() {
            return;
        }
        let host = followed.host();
        let on = phone.connections.number_up(&host);
        let watched = followed.watch(&phone, on);
        if watched.is_err() && phone.connections.replaced(&host, on) {
            continue;
        }
        phone.follows.tell(followed, watched.as_ref().map(drop));
        match watched {
            Ok(watching) => {
                failed = None;
                match watching.hand_on(&phone, followed, woken, on) {
                    Over::Stopped => return,
                    Over::Again => continue,
                    Over::Ended => {}
                }
            }
            Err(error) => log::debug!("couldn't follow {followed:?}: {error}"),
        }
        let heartbeat = phone.config.heartbeat;
        let app = if followed.of_app() { phone.app_opened(host) } else { 0 };
        let at = (on, app);
        if failed.replace(at) == Some(at) {
            wait = (wait * 2).min(heartbeat * LONGEST_WAIT);
        } else {
            wait = heartbeat;
            if let Some(lost) = followed.lost() {
                lost.hand(&phone, on, app);
            }
        }
        if !phone.pause(wait, woken) {
            return;
        }
    }
}

impl Follows {
    /// Whether `followed` is still followed.
    pub fn follows(&self, followed: &Followed) -> bool {
        self.followed.lock().contains_key(followed)
    }

    /// Whether someone waits for what asking for `followed` comes to.
    fn is_asked(&self, followed: &Followed) -> bool {
        (self.followed.lock().get(followed)).is_some_and(|keeper| !keeper.asked.is_empty())
    }

    /// Tells who waits for it what asking for `followed` came to.
    fn tell(&self, followed: &Followed, came: Result<(), &PhoneError>) {
        let mut held = self.followed.lock();
        for asked in held.get_mut(followed).into_iter().flat_map(|keeper| keeper.asked.drain(..)) {
            let _ = asked.send(came.map_err(Clone::clone));
        }
    }
}

impl Followed {
    /// The host it was asked of.
    pub fn host(&self) -> DeviceId {
        match self {
            Followed::Part(host, _)
            | Followed::OpenThreads(host)
            | Followed::Settings(host)
            | Followed::Look(host)
            | Followed::Accounts(host)
            | Followed::Checkout { host, .. } => *host,
        }
    }

    /// Whether a Mac's app says it.
    fn of_app(&self) -> bool {
        match self {
            Followed::Part(_, part) => part.of_app(),
            Followed::Settings(_) | Followed::Look(_) | Followed::Accounts(_) => true,
            Followed::OpenThreads(_) | Followed::Checkout { .. } => false,
        }
    }

    /// Whether it's a list asked for (`Listed`), rather than a stream of states.
    fn is_list(&self) -> bool {
        match self {
            Followed::Part(_, part) => !part.of_app(),
            Followed::OpenThreads(_) => true,
            _ => false,
        }
    }

    /// What's said of it while it can't be followed: of a part of the home, that it said all it
    /// will; nothing of a Mac's look and its accounts, which stay as it said them last, nor of the
    /// threads open.
    fn lost(&self) -> Option<Handed> {
        let lost = match self.clone() {
            Followed::Part(host, part) => Handed::Unheard { host, part },
            Followed::Settings(host) => Handed::Update(Update::Settings {
                host,
                branch_prefix: None,
                themes: None,
            }),
            Followed::Look(_) | Followed::Accounts(_) | Followed::OpenThreads(_) => return None,
            Followed::Checkout { host, worktree } => Handed::Update(Update::Checkout {
                host,
                worktree,
                checkout: None,
            }),
        };
        Some(lost)
    }

    /// It followed, where it's held, asked for on its host's connection numbered `on`. A list is
    /// asked for with no connection up, dialing one, only when someone waits for it.
    fn watch(&self, phone: &Arc<Shared>, on: Option<u64>) -> Result<Box<dyn Watching>, PhoneError> {
        if self.is_list() && on.is_none() && !phone.follows.is_asked(self) {
            return Err(PhoneError::NoAnswer);
        }
        let listed = |()| -> Box<dyn Watching> { Box::new(Listed) };
        match self.clone() {
            Followed::Part(host, Part::Projects) => lists::projects(phone, host).map(listed),
            Followed::Part(host, Part::Chats) => lists::threads(phone, host).map(listed),
            Followed::Part(host, Part::Terminals) => lists::terminals::list(phone, host).map(listed),
            Followed::Part(mac, Part::Tabs) => layouts::watch(phone, mac),
            Followed::Part(mac, Part::Spaces) => spaces::watch(phone, mac),
            Followed::OpenThreads(host) => chats::opening::reopen(phone, host).map(listed),
            Followed::Settings(host) => macs::watch_settings(phone, host),
            Followed::Look(host) => macs::watch_look(phone, host),
            Followed::Accounts(host) => macs::watch_accounts(phone, host),
            Followed::Checkout { host, worktree } => checkouts::watch(phone, host, worktree),
        }
    }
}
