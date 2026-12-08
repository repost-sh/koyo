//! Where the launcher's new chat opens: one of the agents, in Koyo's chat view or in the
//! agent's own CLI. The field shows it while the kind is Chat, ← and → go
//! through the places there are, and the one shown is the person's from then on: the same
//! settings as Settings > Chat keeps, the agent new chats are on and where its chats run.

use gpui_kit::{App, Context};
use koyo_agent::protocol::methods::ProviderStatus;
use koyo_daemon::harnesses;

use super::Kind;
use super::view::Launcher;

use crate::list::around;
use crate::providers;
use crate::settings::{self, Harness};

/// A place a new chat opens: on `provider`, in what `runs_in` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatIn {
    pub provider: harnesses::Harness,
    pub runs_in: Harness,
}

impl ChatIn {
    /// What the field calls it: the agent's name, and that it's its CLI when it is.
    pub fn label(self) -> String {
        let name = self.provider.name();
        match self.runs_in {
            Harness::Koyo => name.to_owned(),
            Harness::Cli => format!("{name} · CLI"),
        }
    }
}


impl Launcher {
    /// Where the new chat opens, while the launcher opens one: what the field shows.
    pub(super) fn chat_in(&self, cx: &App) -> Option<ChatIn> {
        if self.kind != Kind::Chat {
            return None;
        }
        current(cx)
    }

    /// Has the new chat open in the place `by` steps on, from now on. Whether it did: not with
    /// another kind picked, or nowhere else to open one.
    pub(super) fn step_chat_in(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        let statuses = (self.shell.upgrade())
            .map(|shell| shell.read(cx).provider_statuses(&self.here.host, cx))
            .unwrap_or_default();
        let place = (self.kind == Kind::Chat).then(|| next(by, &statuses, cx));
        let Some(place) = place.flatten() else {
            return false;
        };
        choose(place, cx);
        cx.notify();
        true
    }

    /// ← at the field's start, with nothing selected, goes to the place before the one the new
    /// chat opens in; elsewhere it moves the caret.
    pub(super) fn previous_chat_place(&mut self, cx: &mut Context<Self>) {
        let at_start = self.input.read(cx).selected_range() == (0..0);
        if !(at_start && self.step_chat_in(-1, cx)) {
            cx.propagate();
        }
    }
}

/// The places a new chat can open, in the order the settings list the agents: each agent
/// the host says is ready in `statuses`, and the person has on, in Koyo's chat view if it has
/// one, then in its own CLI if its chats run in one. Nowhere before the host said how its
/// providers stand.
pub fn places(statuses: &[ProviderStatus], cx: &App) -> Vec<ChatIn> {
    let gemini = settings::get(cx).gemini_enabled;
    let mut places = Vec::new();
    for provider in harnesses::Harness::ALL {
        let offered = (statuses.iter())
            .find(|status| status.provider == provider.word())
            .filter(|status| providers::offered(status, gemini));
        let Some(status) = offered else {
            continue;
        };
        if status.chat_view.is_some() {
            places.push(ChatIn { provider, runs_in: Harness::Koyo });
        }
        if status.cli.is_some() {
            places.push(ChatIn { provider, runs_in: Harness::Cli });
        }
    }
    places
}

/// Where a new chat opens now, as the person's settings have it; none on a provider that
/// isn't one of Koyo's own.
pub fn current(cx: &App) -> Option<ChatIn> {
    let settings = settings::get(cx);
    let provider = settings.default_chat_provider.parse::<harnesses::Harness>().ok()?;
    Some(ChatIn { provider, runs_in: settings.new_chats_run_in() })
}

/// The place `by` steps on from the one new chats open in, round the ends of the places the
/// host's `statuses` leave; from one that isn't among them, the first. None while there's
/// nowhere else.
pub fn next(by: isize, statuses: &[ProviderStatus], cx: &App) -> Option<ChatIn> {
    let places = places(statuses, cx);
    let now = current(cx);
    let next = match places.iter().position(|place| Some(*place) == now) {
        Some(at) => places[around(at, by, places.len())],
        None => *places.first()?,
    };
    (Some(next) != now).then_some(next)
}

/// New chats open in `place` from now on.
pub fn choose(place: ChatIn, cx: &mut App) {
    settings::update(cx, |settings| {
        place.provider.word().clone_into(&mut settings.default_chat_provider);
        settings.chat_cli_mut(place.provider).runs_in = place.runs_in;
    });
}
