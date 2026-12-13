//! The hosts the window reaches (`docs/remote.md` 6.1, 6.8; `docs/hosts.md` 6.1): this machine,
//! whose own daemons only the app starts, stops and replaces, and the pool's other members, whose
//! daemons it only connects to, through what the gateway opens to them. Each is known by its
//! `HostId`, with its name, its terminal client, and for a member how its link stands, which the
//! rows of its worktrees and their tabs say (`Hosts::on_row`). A leaf beside `place`:
//! what it needs of the app is given to it, and the app watches it for what changes.
//!
//! A host's services join it the same way: this machine's own type of each in `Own`, and in
//! `Through` a member's client made from the connector the member was listed with, typed by the
//! service's client, which can only connect.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::Arc;

use gpui_kit::{App, Global, SharedString};
use koyo_agent::agent_client::AgentClient;
use koyo_agent::client::{Client, Connector};
use koyo_agent::protocol::methods::{ClientKind, HelloParams};
use koyo_agent::own::OwnHost;
use koyo_gateway_control::{Behind, DeviceId, Service, System};
use koyo_term::{OwnTerminals, TermClient};
use koyo_workspace_control::OwnWorkspace;

use crate::checklist::Line;
use crate::place::HostId;

mod link;
mod pool;
mod retry;
#[cfg(test)]
mod tests;

pub use link::{Heard, Link};
pub use pool::{Pool, follow_pool};
pub use retry::{REACHING, Retry};
use retry::Wake;

/// What this machine is called among the hosts while the gateway doesn't say: remote access is
/// off.
const THIS: &str = "This Mac";

/// Reaches a member's agent host: what the gateway opens to it (`docs/remote.md` 5.1), a
/// connection nothing has been said on, which the app's client says its hello on, and a window
/// pipe the app serves is dialed on.
pub type ChatConnector = Connector;

/// Dials a host's agent host again, for a window pipe the app serves.
pub type ChatDial = Arc<Connector>;

/// One of the pool's other members that is a host, as the gateway lists it, with a connector for
/// each of its services.
pub struct Member {
    pub key: DeviceId,
    pub name: String,
    /// The system it said it runs, which the pool keeps while it's away; none until a member
    /// whose entry is from before devices said their system says it.
    pub system: Option<System>,
    /// Whether this device's gateway has a connection to its gateway.
    pub connected: bool,
    /// Which of it and this device is behind the other, and the release that one needs, as the
    /// devices list says it (`docs/remote.md` 5.5).
    pub behind: Option<Behind>,
    pub terminals: koyo_term::Connector,
    pub chats: ChatConnector,
    pub workspace: koyo_workspace_control::Connector,
}

#[cfg(test)]
impl Member {
    /// The member `key`, called `name`, none of whose services can be reached, as a test's.
    pub fn unreachable(key: DeviceId, name: &str) -> Member {
        use std::io::{Error, ErrorKind};
        let refused = || Error::new(ErrorKind::ConnectionRefused, "nobody listens");
        Member {
            key,
            name: name.to_owned(),
            system: None,
            connected: false,
            behind: None,
            terminals: Box::new(move || Err(refused())),
            chats: Box::new(move || Err(refused())),
            workspace: Box::new(move || Err(refused())),
        }
    }
}

/// What a worktree's row in the sidebar says of its host after its branch (`Hosts::on_row`).
#[derive(Debug, Default)]
pub struct OnRow {
    /// The host's name: none on this machine, nor for a host the pool doesn't list.
    pub name: Option<SharedString>,
    /// How its link stands while it isn't online, which the row keeps as it keeps its mark at
    /// its end, the name giving way first. The worktree's tabs say it too, after their titles.
    pub link: Option<Line>,
}

/// This machine's own daemons, which only the app starts, stops and replaces: none of each where
/// Koyo's can't be found, as in a test.
#[derive(Default)]
pub struct Own {
    /// The terminal daemon of the app's data folder, with its client.
    pub terminals: Option<OwnTerminals>,
    /// The agent host of the app's data folder, with its client.
    pub chats: Option<OwnHost>,
    /// The workspace service of the app's data folder, with its client.
    pub workspace: Option<(OwnWorkspace, Arc<koyo_workspace_control::Client>)>,
}

/// A member's daemons, which the app only connects to, and what their connections last did.
pub struct Through {
    terminals: Arc<TermClient>,
    chats: Arc<AgentClient>,
    /// Its agent host dialed again, for a window pipe.
    dial: ChatDial,
    workspace: Arc<koyo_workspace_control::Client>,
    /// The system the gateway last listed it with.
    system: Option<System>,
    /// Whether the gateway last listed it connected, and its word to those who wait to reach it
    /// that it is again.
    connected: bool,
    /// Which of it and this device is behind the other, as the devices list says it.
    behind: Option<Behind>,
    wake: Wake,
    heard: BTreeMap<Service, Heard>,
}

impl Through {
    /// The clients of `member`'s services; none if a client's thread couldn't be started.
    fn of(member: Member) -> io::Result<Through> {
        let dial: ChatDial = Arc::new(member.chats);
        let hello = HelloParams::new(ClientKind::App, env!("CARGO_PKG_VERSION"));
        let reaching = Arc::clone(&dial);
        Ok(Through {
            terminals: TermClient::over(member.terminals, env!("CARGO_PKG_VERSION")),
            chats: AgentClient::over(move || Client::over(reaching()?, &hello)?.agreed())?,
            dial,
            workspace: Arc::new(koyo_workspace_control::Client::over(
                member.workspace,
                env!("CARGO_PKG_VERSION"),
            )),
            system: member.system,
            connected: member.connected,
            behind: member.behind,
            wake: Wake::default(),
            heard: BTreeMap::new(),
        })
    }

    /// An attempt failing makes the link offline, a connection ending makes it reconnecting,
    /// and with every followed service up it's online. Nothing heard yet, it's being reached.
    fn link(&self) -> Link {
        let heard = |word: Heard| self.heard.values().any(|said| *said == word);
        if heard(Heard::Failed) {
            Link::Offline
        } else if heard(Heard::Ended) || self.heard.is_empty() {
            Link::Reconnecting
        } else {
            Link::Online
        }
    }
}

/// How a host's daemons are reached.
pub enum Reach {
    /// This machine's.
    Own(Own),
    /// A member's.
    Through(Through),
}

pub struct Host {
    id: HostId,
    name: String,
    reach: Reach,
}

impl Host {
    pub fn id(&self) -> HostId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn reach(&self) -> &Reach {
        &self.reach
    }

    /// The client of its terminal daemon: none on this machine where Koyo's daemon can't be
    /// found.
    pub fn terminals(&self) -> Option<&Arc<TermClient>> {
        match &self.reach {
            Reach::Own(own) => own.terminals.as_ref().map(|own| &own.client),
            Reach::Through(through) => Some(&through.terminals),
        }
    }

    /// The client of its agent host: none on this machine where Koyo's agent host can't be
    /// found.
    pub fn chats(&self) -> Option<&Arc<AgentClient>> {
        match &self.reach {
            Reach::Own(own) => own.chats.as_ref().map(OwnHost::client),
            Reach::Through(through) => Some(&through.chats),
        }
    }

    /// Its agent host dialed afresh, for a window pipe the app serves: none on this machine where
    /// Koyo's agent host can't be found.
    pub fn dial_chats(&self) -> Option<ChatDial> {
        match &self.reach {
            Reach::Own(own) => {
                let socket = own.chats.as_ref()?.dir().socket();
                let dial: Connector = Box::new(move || koyo_daemon::connect(&socket));
                Some(Arc::new(dial))
            }
            Reach::Through(through) => Some(Arc::clone(&through.dial)),
        }
    }

    /// The client of its workspace service, which every project and worktree flow acts through:
    /// none on this machine where Koyo's service can't be found.
    pub fn workspace(&self) -> Option<&Arc<koyo_workspace_control::Client>> {
        match &self.reach {
            Reach::Own(own) => own.workspace.as_ref().map(|(_, client)| client),
            Reach::Through(through) => Some(&through.workspace),
        }
    }

    /// Its word to those who wait to reach it that it came back: this machine's never comes.
    fn wake(&self) -> Wake {
        match &self.reach {
            Reach::Own(_) => Wake::default(),
            Reach::Through(through) => through.wake.clone(),
        }
    }

    /// The system it runs: this machine's own, a member's as the pool keeps it, online or not;
    /// none for a member whose entry is from before devices said their system, until it says it.
    pub fn system(&self) -> Option<System> {
        match &self.reach {
            Reach::Own(_) => Some(System::THIS),
            Reach::Through(through) => through.system,
        }
    }

    /// Which of it and this machine is behind the other, as a member, and the release that one
    /// needs, as the devices list says it.
    pub fn behind(&self) -> Option<&Behind> {
        match &self.reach {
            Reach::Own(_) => None,
            Reach::Through(through) => through.behind.as_ref(),
        }
    }

    /// How its link stands; this machine has none.
    pub fn link(&self) -> Option<Link> {
        match &self.reach {
            Reach::Own(_) => None,
            Reach::Through(through) => Some(through.link()),
        }
    }

    /// What a terminal's pane and a chat say while it can't be reached: "Can't reach {host}."
    /// (`docs/remote.md` 10.3), the details being the log's, and how its link stands its
    /// worktrees' rows' (`Hosts::on_row`). None on this machine, whose own daemons are spoken of
    /// in their own words.
    pub fn unreached(&self) -> Option<SharedString> {
        self.link()?;
        Some(format!("Can't reach {}.", self.name).into())
    }
}

/// The hosts, this machine first.
pub struct Hosts {
    this: Host,
    /// This machine's key in the pool while remote access is on, which a move to it names it by
    /// (`docs/hosts.md` 4.2).
    this_key: Option<DeviceId>,
    members: BTreeMap<DeviceId, Host>,
    /// The keys of the pool's other members that are hosts while the gateway shows the pool, on
    /// the network or not: none while it shows none, as before it first answers or while it
    /// can't be reached.
    pool: Option<BTreeSet<DeviceId>>,
}

impl Global for Hosts {}

impl Hosts {
    /// This machine alone, with its `own` daemons.
    pub fn new(own: Own) -> Hosts {
        Hosts {
            this: Host {
                id: HostId::This,
                name: THIS.to_owned(),
                reach: Reach::Own(own),
            },
            this_key: None,
            members: BTreeMap::new(),
            pool: None,
        }
    }

    pub fn global(cx: &App) -> &Hosts {
        cx.global::<Hosts>()
    }

    pub fn this(&self) -> &Host {
        &self.this
    }

    /// This machine's own daemons, which alone are started, stopped or replaced.
    pub fn own(&self) -> Option<&Own> {
        match &self.this.reach {
            Reach::Own(own) => Some(own),
            Reach::Through(_) => None,
        }
    }

    /// This machine's own terminal daemon and its client, which alone stops or replaces it.
    pub fn own_terminals(&self) -> Option<&OwnTerminals> {
        self.own()?.terminals.as_ref()
    }

    /// This machine's own agent host and its client, which alone is told the machine's settings,
    /// sets Koyo up in a provider's CLI, or is replaced or stopped.
    pub fn own_chats(&self) -> Option<&OwnHost> {
        self.own()?.chats.as_ref()
    }

    /// This machine's own workspace service, which alone is made this build's.
    pub fn own_workspace(&self) -> Option<&OwnWorkspace> {
        self.own()?.workspace.as_ref().map(|(own, _)| own)
    }

    /// This machine is the pool's device `this` from now on, by its key and its name, as the
    /// gateway calls it while remote access is on; with none, it's "This Mac", with no key.
    pub fn name_this(&mut self, this: Option<(DeviceId, String)>) {
        let (key, name) = this.unzip();
        self.this_key = key;
        self.this.name = name.unwrap_or_else(|| THIS.to_owned());
    }

    /// The pool's key of the host `id`: none for this machine while remote access is off.
    pub fn key_of(&self, id: &HostId) -> Option<DeviceId> {
        match id {
            HostId::This => self.this_key,
            HostId::Member(key) => Some(*key),
        }
    }

    /// The host the pool knows by `key`: this machine by its own.
    pub fn id_of(&self, key: DeviceId) -> HostId {
        if self.this_key == Some(key) {
            HostId::This
        } else {
            HostId::Member(key)
        }
    }

    pub fn get(&self, id: &HostId) -> Option<&Host> {
        match id {
            HostId::This => Some(&self.this),
            HostId::Member(key) => self.members.get(key),
        }
    }

    /// Every host: this machine, then the members by their keys.
    pub fn all(&self) -> impl Iterator<Item = &Host> {
        std::iter::once(&self.this).chain(self.members.values())
    }

    /// What the row of a worktree on host `id` says after its branch:
    /// nothing on this machine; a member's name, and how its link stands while it isn't online;
    /// and "Offline" alone for a host the pool doesn't list, as before the gateway first does,
    /// whose worktrees the window shows as it last knew them.
    pub fn on_row(&self, id: &HostId) -> OnRow {
        if id.is_this() {
            return OnRow::default();
        }
        let host = self.get(id);
        OnRow {
            name: host.map(|host| host.name().to_owned().into()),
            link: host.map_or(Some(Link::Offline), Host::link).and_then(Link::said),
        }
    }

    /// The pool's other members that are hosts are `members` from now on: a member listed again
    /// keeps its clients, with their connections, and its link, as its connectors reach the same
    /// host, and takes its name, its system and how it stands; one no longer listed goes. One the
    /// gateway has a connection to again is reached at once by whatever waited to (`Retry`).
    pub fn set_members(&mut self, members: Vec<Member>) {
        let mut were = std::mem::take(&mut self.members);
        for member in members {
            let key = member.key;
            let host = if let Some(mut host) = were.remove(&key) {
                if let Reach::Through(through) = &mut host.reach {
                    let was = std::mem::replace(&mut through.connected, member.connected);
                    through.system = member.system;
                    through.behind = member.behind;
                    if member.connected && !was {
                        through.wake.came_back();
                    }
                }
                Host {
                    name: member.name,
                    ..host
                }
            } else {
                let name = member.name.clone();
                match Through::of(member) {
                    Ok(through) => Host {
                        id: HostId::Member(key),
                        name,
                        reach: Reach::Through(through),
                    },
                    Err(error) => {
                        log::error!("can't make the clients of {name}: {error}");
                        continue;
                    }
                }
            };
            self.members.insert(key, host);
        }
    }

    /// The connection to `service` of host `id` did as `word` says: whether that's news. This
    /// machine has no link to change.
    pub fn heard(&mut self, id: &HostId, service: Service, word: Heard) -> bool {
        let HostId::Member(key) = id else {
            return false;
        };
        let Some(Reach::Through(through)) = self.members.get_mut(key).map(|host| &mut host.reach)
        else {
            return false;
        };
        through.heard.insert(service, word) != Some(word)
    }

    /// Whether `word` of `service` of host `id` would be news.
    fn news(&self, id: &HostId, service: Service, word: Heard) -> bool {
        match self.get(id).map(Host::reach) {
            Some(Reach::Through(through)) => through.heard.get(&service) != Some(&word),
            Some(Reach::Own(_)) | None => false,
        }
    }

    /// This machine's terminals are `own`'s from now on, as a test's stand-in.
    #[cfg(test)]
    pub fn use_own_terminals(&mut self, own: OwnTerminals) {
        if let Reach::Own(this) = &mut self.this.reach {
            this.terminals = Some(own);
        }
    }

    /// This machine's agent host is `own` from now on, as a test's stand-in.
    #[cfg(test)]
    pub fn use_own_chats(&mut self, own: OwnHost) {
        if let Reach::Own(this) = &mut self.this.reach {
            this.chats = Some(own);
        }
    }

    /// This machine's workspace service is `workspace` from now on: a test's or a visual check's
    /// stand-in, or none, for a window whose projects a visual check feeds it.
    #[cfg(any(test, feature = "visual-check"))]
    pub fn use_own_workspace(
        &mut self,
        workspace: Option<(OwnWorkspace, Arc<koyo_workspace_control::Client>)>,
    ) {
        if let Reach::Own(this) = &mut self.this.reach {
            this.workspace = workspace;
        }
    }
}

/// Sets the hosts up with this machine alone and its `own` daemons, as the app starts.
pub fn init(cx: &mut App, own: Own) {
    cx.set_global(Hosts::new(own));
}

/// The pool's other members are `members` from now on (`Hosts::set_members`), as a test's.
#[cfg(test)]
pub fn set_members(cx: &mut App, members: Vec<Member>) {
    cx.global_mut::<Hosts>().set_members(members);
}

/// What a client following `service` of host `id` heard of its connection, `word`; those who
/// watch the hosts hear only news.
pub fn heard(cx: &mut App, id: &HostId, service: Service, word: Heard) {
    if Hosts::global(cx).news(id, service, word) {
        cx.global_mut::<Hosts>().heard(id, service, word);
    }
}
