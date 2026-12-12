//! A restart into an update (`updates::RestartToUpdate`) and the agent host, once the pages
//! have been asked whether the person may leave them. The staged release says the version of the agent host it
//! carries (`updates::restart_brings`); the host that runs in the app's data folder, if one
//! does, says its own in its hello, asked without starting one.
//! - None runs, or one of the release's version: the release is handed over and the app ends.
//!   The host carries on, and the Koyo that opens uses it.
//! - One of another version with no chat at work: the release is handed over, the host
//!   stopped, and the app ends. The Koyo that opens starts its own.
//! - One of another version with chats at work: the person is asked. Update Now does as above,
//!   and their running turns stop; Later hands nothing over, so the release stays staged.
//!
//! The host is stopped only once the installer has started. With none started the update has
//! failed, the app stays open, and its chats are as they were. Started, the app ends in a
//! moment, so the host is stopped for good: the app's client mustn't start it again meanwhile.
//! The host to stop is found as it's stopped, not before: asking may open the window again,
//! whose chats then have a client of their own, the one that must start it no more.
//! Terminals carry on whatever the release carries, as their daemon is kept apart from it.

use gpui_kit::{
    App, AppContext as _, Context, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Window, div, px,
};
use koyo_agent::client::connect_if_running;
use koyo_agent::protocol::methods::{ClientKind, Empty, ThreadsWatch};
use koyo_agent::protocol::wire::HOST_VERSION;
use koyo_daemon::DaemonDir;

use super::dialog::{GAP, WIDTH, what_runs};
use super::host::AgentHost;
use crate::modal::{self, Button, FOOTER, HEADING_LINE, LINE, PADDING, SMALL_LINE, Tone};
use crate::model::titles_at_work;
use crate::theme;
use crate::updates::{self, Version};

/// What the restart does to the agent host.
#[derive(Debug, PartialEq)]
enum Meeting {
    /// None runs, or one of the release's version, which carries on for the Koyo that opens.
    CarriesOn,
    /// One of another version, with no chat at work: stopped without asking.
    Stops,
    /// One of another version, with chats at work: the person says when.
    Asks(Chats),
}

/// What becomes of the agent host as the release is handed over.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Host {
    CarriesOn,
    Stops,
}

/// The chats at work on a host the restart would stop.
#[derive(Debug, PartialEq)]
enum Chats {
    /// By title, from a host of this Koyo's version, which lists them.
    Named(Vec<String>),
    /// On a host that doesn't list them: a busy one of yet another version, which lists its
    /// chats to its own build alone, or one whose list didn't come.
    Unnamed,
}

/// Deals with the agent host the staged release meets, then hands the release over to reopen
/// and ends the app, or asks first.
pub(super) fn end_into_update(cx: &mut App) {
    let Some(brings) = updates::restart_brings(cx) else {
        return;
    };
    let Some(dir) = AgentHost::find(cx).map(|host| host.dir().clone()) else {
        return hand_over_then_quit(Host::CarriesOn, cx);
    };
    cx.spawn(async move |cx| {
        let meeting = (cx.background_spawn(async move { meet(&dir, brings.agent_host) })).await;
        cx.update(|cx| match meeting {
            Meeting::CarriesOn => hand_over_then_quit(Host::CarriesOn, cx),
            Meeting::Stops => hand_over_then_quit(Host::Stops, cx),
            Meeting::Asks(chats) => ask(brings.version, chats, cx),
        });
    })
    .detach();
}

/// What the restart does to the agent host in `dir`, for a release that carries one of version
/// `carried`: asked of the host that runs there, starting none. One that doesn't say its
/// version is left as it is, to the Koyo that opens. Blocks.
fn meet(dir: &DaemonDir, carried: u32) -> Meeting {
    let connected = match connect_if_running(dir, ClientKind::App) {
        Ok(Some(connected)) => connected,
        Ok(None) => return Meeting::CarriesOn,
        Err(error) => {
            log::warn!("updates: the agent host didn't say its version, and carries on: {error}");
            return Meeting::CarriesOn;
        }
    };
    let running = connected.hello.version;
    if running == carried {
        return Meeting::CarriesOn;
    }
    log::info!("updates: the release carries agent host {carried}, and {running} runs");
    if running != HOST_VERSION {
        return if connected.hello.busy {
            Meeting::Asks(Chats::Unnamed)
        } else {
            Meeting::Stops
        };
    }
    match connected.client.request::<ThreadsWatch>(&Empty {}) {
        Ok(summaries) => match titles_at_work(&summaries) {
            titles if titles.is_empty() => Meeting::Stops,
            titles => Meeting::Asks(Chats::Named(titles)),
        },
        Err(error) => {
            log::warn!("updates: couldn't list the chats at work on the agent host: {error}");
            Meeting::Asks(Chats::Unnamed)
        }
    }
}

/// Hands the staged release over to reopen and, once the installer has started, stops the
/// app's agent host if the restart stops it, and quits. With no installer started, nothing is
/// stopped: the update says it failed and the app stays open.
fn hand_over_then_quit(host: Host, cx: &mut App) {
    let handed = updates::hand_over_to_reopen(cx);
    cx.spawn(async move |cx| {
        if !handed.await {
            return;
        }
        let running = match host {
            Host::CarriesOn => None,
            Host::Stops => cx.update(|cx| AgentHost::find(cx)),
        };
        if let Some(running) = running {
            let stopped = (cx.background_spawn(async move { running.stop_for_good() })).await;
            if let Err(error) = stopped {
                log::warn!("couldn't stop the agent host before updating: {error}");
            }
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Asks over the window when to update, opening it again first if it was closed. With no
/// window to ask in, nothing is handed over, and the release stays staged.
fn ask(version: Version, chats: Chats, cx: &mut App) {
    super::over_window(cx, move |window, cx| {
        let Some(window) = window else {
            log::warn!("updates: no window to ask in, so Koyo {version} stays staged");
            return;
        };
        let dialog = UpdateDialog { version, chats };
        (window.update(cx, |_, window, cx| {
            modal::open(WIDTH, HEIGHT, window, cx, |_, _| dialog);
        }))
        .ok();
    });
}

/// Its heading, what stops on up to two lines, why, and the footer.
const HEIGHT: f32 =
    2. * PADDING + HEADING_LINE + GAP + 2. * LINE + GAP + SMALL_LINE + 2. * GAP + FOOTER;

pub(crate) struct UpdateDialog {
    /// The release staged.
    version: Version,
    /// What stopping the host ends.
    chats: Chats,
}

impl UpdateDialog {
    fn what_stops(&self) -> SharedString {
        match &self.chats {
            Chats::Named(titles) => what_runs(&[], titles),
            Chats::Unnamed => "Chats are still running.".into(),
        }
    }

    fn why(&self) -> &'static str {
        match &self.chats {
            Chats::Named(titles) if titles.len() == 1 => {
                "The update brings a new agent host, so it stops."
            }
            Chats::Named(_) | Chats::Unnamed => {
                "The update brings a new agent host, so they stop."
            }
        }
    }

    /// Updates now, as its Update Now button does: hands the release over, stops the host and
    /// quits. Chosen twice, the second finds nothing staged to hand over.
    pub(crate) fn update_now(&mut self, cx: &mut Context<Self>) {
        modal::close(cx);
        hand_over_then_quit(Host::Stops, cx);
    }
}

impl Render for UpdateDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(modal::heading(format!("Update to Koyo {}?", self.version)))
            .child(
                div()
                    .h(px(2. * LINE))
                    .overflow_hidden()
                    .child(self.what_stops()),
            )
            .child(modal::small_line().text_color(p.muted).child(self.why()))
            .child(div().flex_1())
            .child(
                modal::footer(None, p)
                    .child(
                        Button::new("update-later", "Later", Tone::Plain)
                            .on_click(|_, window, cx| modal::dismiss(window, cx)),
                    )
                    .child(
                        Button::new("update-now", "Update Now", Tone::Danger)
                            .on_click(cx.listener(|this, _, _, cx| this.update_now(cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests;
