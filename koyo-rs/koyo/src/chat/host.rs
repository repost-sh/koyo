//! The host the chats are of, this machine's or another's, and finding this machine's; what the
//! host is told of the person's preferences and asked to set up of Koyo in a provider's CLI,
//! and the loop over what it says.

use std::collections::{HashMap, HashSet};
#[cfg(test)]
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::{App, AppContext as _, Context, Global, Task};
use koyo_agent::agent_client::AgentClient;
use koyo_agent::client;
use koyo_agent::own::OwnHost;
use koyo_agent::protocol::cli::SetupParams;
use koyo_agent::protocol::methods::{ClientKind, CliSetup, HelloParams, Preferences};
use koyo_host::daemons::{AgentHost, Daemon};

use super::{Chats, Connection, catalog};
use crate::blocking::Blocking;
use crate::hosts::{Host, Hosts};
use crate::place::HostId;
use crate::settings;

/// How long the loop waits between batches: what arrives meanwhile is applied together.
const FRAME: Duration = Duration::from_millis(16);
/// The folder of the app's data the files of the host's messages are read into.
const READ_FILES: &str = "chat-attachments";

/// The loop over what the host says: it takes one notice, then all that wait, applies them
/// together and waits out the frame, so that nothing is applied more than once a frame.
pub(super) fn follow(client: &AgentClient, cx: &mut Context<Chats>) -> Task<()> {
    let mut inbox = client.subscribe();
    cx.spawn(async move |this, cx| {
        while let Some(first) = inbox.next().await {
            let mut notices = vec![first];
            while let Ok(notice) = inbox.try_recv() {
                notices.push(notice);
            }
            if this
                .update(cx, |this, cx| this.take_in(notices, cx))
                .is_err()
            {
                return;
            }
            cx.background_executor().timer(FRAME).await;
        }
    })
}

impl Chats {
    /// The chats of host `on`, whose agent host's client the hosts registry has: reached with
    /// the first chat tab, but for this machine's own host, which a person who has chats has
    /// started now, to bring their tabs back. This machine has none to reach where Koyo's agent
    /// host isn't installed; tests start no host and read none, as the person's chats aren't
    /// theirs.
    pub fn of(on: HostId, cx: &mut Context<Self>) -> Self {
        let client = Hosts::global(cx).get(&on).and_then(Host::chats).cloned();
        let connection = match client {
            Some(_) => Connection::Idle,
            None => Connection::Failed("Koyo's agent host isn't installed.".into()),
        };
        let _following = client.as_deref().map(|client| follow(client, cx));
        let _accounts = crate::accounts::try_accounts(cx).map(|entity| {
            cx.subscribe(
                &entity,
                |this, _, _: &crate::accounts::AntigravityProfileChanged, cx| this.write_machine(cx),
            )
        });
        let mut chats = Chats {
            on,
            client,
            summaries: HashMap::new(),
            cli: HashMap::new(),
            held: HashSet::new(),
            checkouts: HashMap::new(),
            threads: HashMap::new(),
            catalogs: HashMap::new(),
            waiting: HashSet::new(),
            providers: cx.new(|_| Vec::new()),
            asking_providers: catalog::ProvidersAsk::default(),
            connection,
            settling: HashMap::new(),
            connecting: None,
            pipes: super::pipes::Pipes::default(),
            told_preferences: None,
            written_machine: None,
            read_files_into: settings::data_dir()
                .filter(|_| !cfg!(test))
                .map(|data| data.join(READ_FILES)),
            _settings: settings::on_change(cx, Self::settings_changed),
            _accounts,
            _following,
        };
        chats.settings_changed(cx);
        if (chats.own_host(cx)).is_some_and(|own| client::has_store(own.dir())) {
            chats.connect(cx);
        }
        chats
    }

    /// This machine's own host, when the chats are of it: only it is replaced or stopped.
    pub(crate) fn own_host<'a>(&self, cx: &'a App) -> Option<&'a OwnHost> {
        (Hosts::global(cx).own_chats()).filter(|_| self.on.is_this())
    }

    /// Koyo's settings changed: the host hears the person's preferences, and this machine's
    /// own host what they say of the machine, if either is news.
    fn settings_changed(&mut self, cx: &mut Context<Self>) {
        self.tell_preferences(cx);
        self.write_machine(cx);
    }

    /// Talks to this machine's host as the stand-in `own` plays it from now on, which the hosts
    /// registry has as this machine's own.
    #[cfg(test)]
    pub(crate) fn use_own(&mut self, own: OwnHost, cx: &mut Context<Self>) {
        let client = Arc::clone(own.client());
        cx.global_mut::<Hosts>().use_own_chats(own);
        self.use_over(client, cx);
    }

    /// Reads what the host's messages attach into `folder` from now on.
    #[cfg(test)]
    pub(crate) fn read_files_into(&mut self, folder: &Path) {
        self.read_files_into = Some(folder.to_owned());
    }

    /// Talks to the stand-in host `client` only connects to from now on.
    #[cfg(test)]
    pub(crate) fn use_over(&mut self, client: Arc<AgentClient>, cx: &mut Context<Self>) {
        self._following = Some(follow(&client, cx));
        self.client = Some(client);
        self.connection = Connection::Idle;
        self.told_preferences = None;
        self.written_machine = None;
        self.settings_changed(cx);
    }

    /// Gives the client the person's preferences, if that's news: every connection tells the
    /// host first, so the next session it opens follows them and a new chat starts as they say.
    /// A host reached now is told at once, the last device to tell it winning.
    pub(super) fn tell_preferences(&mut self, cx: &mut Context<Self>) {
        let settings = settings::get(cx);
        let preferences = Preferences {
            default_mode: settings.chat_mode,
            koyo_tools: settings.koyo_tools,
            progress: settings.chat_progress,
            instructions: settings.chat_instructions,
            cli: settings.cli_preferences(),
        };
        if self.told_preferences.as_ref() == Some(&preferences) {
            return;
        }
        self.told_preferences = Some(preferences.clone());
        let told = (self.client.as_ref()).and_then(|client| client.set_preferences(preferences));
        let Some(told) = told else {
            return;
        };
        cx.spawn(async move |chats, cx| match told.await {
            Ok(_) => {
                let _ = chats.update(cx, Chats::refresh_catalogs);
            }
            Err(error) => log::warn!("telling the host the person's preferences: {error}"),
        })
        .detach();
    }

    /// Sets Koyo up in `provider`'s own CLI, or takes it out (`on` false), as the host's own
    /// Koyo has it, and asks the host how its providers stand once that's done, for the page
    /// that asked. It waits its turn behind nothing, and nothing behind it: the provider's own
    /// command may take a while, and the request says all the host needs.
    pub(crate) fn set_up_cli(&mut self, provider: &str, on: bool, cx: &mut Context<Self>) {
        let Some(client) = self.own_host(cx).map(|own| Arc::clone(own.client())) else {
            return;
        };
        let params = SetupParams {
            provider: provider.to_owned(),
            on,
        };
        let asked = cx.background_spawn(async move { client.request::<CliSetup>(&params) });
        cx.spawn(async move |chats, cx| {
            if let Err(error) = asked.await {
                log::warn!("setting Koyo up in a provider's CLI: {error}");
            }
            chats.update(cx, |chats, cx| chats.ask_for_provider(false, cx)).ok();
        })
        .detach();
    }
}

/// This machine's agent host, as the app found it as it started (`init`): `None` in a test, with
/// no data folder, or where the host or this program can't be found.
struct OwnAgentHost(Option<AgentHost>);

impl Global for OwnAgentHost {}

/// Finds this machine's agent host as the app starts, where its program may be looked for on
/// the file system: in the app's data folder, started for this Koyo, whose program a chat runs
/// for Koyo's tools and a chat's CLI runs to report (`koyo_host::daemons`).
pub(super) fn init(cx: &mut App, may: Blocking<'_>) {
    let host = settings::data_dir().filter(|_| !cfg!(test)).and_then(|data| {
        Daemon::agent_host(&data, may)
            .inspect_err(|error| log::warn!("no agent host for the chats: {error}"))
            .ok()
    });
    cx.set_global(OwnAgentHost(host));
}

/// A client of this machine's host, which it starts when none runs, as `init` found it: what the
/// hosts registry keeps for this machine (`crate::hosts`).
pub(crate) fn own_host(cx: &App) -> Option<OwnHost> {
    let host = cx.try_global::<OwnAgentHost>()?.0.as_ref()?;
    let hello = HelloParams::new(ClientKind::App, env!("CARGO_PKG_VERSION"));
    (host.own(hello))
        .inspect_err(|error| log::error!("can't make the agent client: {error}"))
        .ok()
}
