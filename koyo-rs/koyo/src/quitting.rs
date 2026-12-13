//! Quitting: ⌘Q, and Quit Koyo in the app's menu (`crate::bar`), which hears ⌘Q with no window
//! open, no view being left to. Terminals outlive the app in their daemon and chats in the agent
//! host, so a person quitting with some still running says whether they keep running or stop, or
//! has said so for good in Settings → General. Pages that ask to confirm leaving, an Editor's
//! workbench among them, are asked first. Quitting from the Dock or by logging out can't be
//! held up to ask, and leaves them running.
//!
//! A restart into an update (`updates::RestartToUpdate`) is not a quit of what runs: it asks
//! the pages as a quit does, then deals with the agent host (`update.rs`),
//! and ends the app. Terminals aren't asked about and aren't stopped, whatever Settings →
//! General says a quit does: they live in their daemon, and the Koyo that opens picks them up.
//! Chats carry on the same way unless the release carries an agent host of another version
//! than the one that runs, which is stopped, after asking if chats are at work on it.

mod dialog;
mod host;
#[cfg(test)]
mod tests;
mod update;

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{Action, AnyWindowHandle, App, AppContext as _, KeyBinding, actions};
use koyo_term::TermClient;
use koyo_term_control::{Handle, RequestBody, ResponseBody};
use serde::{Deserialize, Serialize};

use crate::settings::{self, checked_menu};
use crate::terminals::{close_all, daemon_client};
use crate::{modal, updates};
use dialog::{HEIGHT, WIDTH};
use host::at_work;

pub(crate) use dialog::QuitDialog;
pub(crate) use host::AgentHost;

actions!(app, [Quit]);

/// What quitting does with the terminals and chats still running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnQuit {
    #[default]
    Ask,
    Keep,
    End,
}

/// Sets what quitting does, from the General settings' menu.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetOnQuit(pub OnQuit);

impl OnQuit {
    const ALL: [OnQuit; 3] = [OnQuit::Ask, OnQuit::Keep, OnQuit::End];

    pub fn label(self) -> &'static str {
        match self {
            OnQuit::Ask => "Ask every time",
            OnQuit::Keep => "Keep running",
            OnQuit::End => "Stop everything",
        }
    }

    /// A menu of the choices with `self` checked.
    pub fn menu(self) -> gpui_kit::component::native_menu::NativeMenu {
        checked_menu(OnQuit::ALL, self, OnQuit::label, |choice| {
            Box::new(SetOnQuit(choice))
        })
    }
}

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
    cx.on_action(|_: &Quit, cx| cx.defer(|cx| ask_all_then(deal_with_what_runs, cx)));
    cx.on_action(|_: &updates::RestartToUpdate, cx| {
        cx.defer(|cx| ask_all_then(update::end_into_update, cx));
    });
    cx.on_action(|SetOnQuit(choice): &SetOnQuit, cx| {
        settings::update(cx, |settings| settings.on_quit = *choice);
    });
}

/// What runs on without the app: the daemon's terminals, to end, with the names of those
/// running, and the titles of the host's chats still at work.
#[derive(Default)]
struct Listed {
    handles: Vec<Handle>,
    running: Vec<String>,
    chats: Vec<String>,
}

/// What's next, by what's been chosen and how much runs.
#[derive(Debug, PartialEq)]
enum Next {
    Quit,
    Ask,
    End,
}

fn next(choice: OnQuit, running: usize) -> Next {
    match choice {
        OnQuit::End => Next::End,
        OnQuit::Ask if running > 0 => Next::Ask,
        OnQuit::Ask | OnQuit::Keep => Next::Quit,
    }
}

/// Asks the pages whether the person may leave them, then goes on to `then`: what runs, for a
/// quit; handing the staged release over, for a restart into it. The main window is opened again
/// first if it was closed while it holds pages, as a page asks only in a window that's open.
fn ask_all_then(then: fn(&mut App), cx: &mut App) {
    let main_away = crate::control::front_shell(cx)
        .is_some_and(|(_, shell)| shell.read(cx).main_closed_holding_pages(cx));
    if !main_away {
        return ask_in_front(then, cx);
    }
    crate::reopen_main_window(cx, move |opened, cx| match opened {
        Ok(()) => ask_all_then(then, cx),
        Err(error) => {
            log::warn!("couldn't open the window to ask in: {error:#}");
            ask_in_front(then, cx);
        }
    });
}

/// Asks the pages over the window in front whether the person may leave them, then goes on to
/// `then`.
fn ask_in_front(then: fn(&mut App), cx: &mut App) {
    let Some((window, shell)) = crate::control::front_shell(cx) else {
        return then(cx);
    };
    (window.update(cx, |_, _, cx| {
        shell.update(cx, |shell, cx| shell.ask_all_then(then, cx));
    }))
    .ok();
}

/// What stopping everything ends, where it runs: the daemon's terminals, and the agent host.
pub(crate) struct Running {
    pub(crate) terminals: Option<Arc<TermClient>>,
    pub(crate) handles: Vec<Handle>,
    pub(crate) host: Option<AgentHost>,
}

/// Acts on the choice made, looking first for what runs on unless it can't matter.
fn deal_with_what_runs(cx: &mut App) {
    if settings::get(cx).on_quit == OnQuit::Keep {
        return cx.quit();
    }
    let terminals = crate::control::front_shell(cx)
        .and_then(|(_, shell)| {
            let shared = shell.read(cx).shared.clone();
            shared.update(cx, |shared, _| shared.terminals.client())
        })
        .or_else(daemon_client);
    let host = AgentHost::find(cx);
    let asking = host.as_ref().map(|host| host.dir().clone());
    cx.spawn(async move |cx| {
        let listing = terminals.clone();
        let listed = cx
            .background_spawn(async move {
                let mut listed = listing.map(|client| listed(&client)).unwrap_or_default();
                listed.chats = asking.map(|dir| at_work(&dir)).unwrap_or_default();
                listed
            })
            .await;
        cx.update(|cx| {
            let running = Running {
                terminals,
                handles: listed.handles.clone(),
                host,
            };
            let count = listed.running.len() + listed.chats.len();
            match next(settings::get(cx).on_quit, count) {
                Next::Quit => cx.quit(),
                Next::End => stop_then_quit(running, cx),
                Next::Ask => ask(running, listed, cx),
            }
        });
    })
    .detach();
}

fn listed(client: &TermClient) -> Listed {
    let list = RequestBody::ListTerminals {
        worktree: None,
        status: None,
    };
    let records = match client.request_if_running(list) {
        Ok(Some(ResponseBody::Terminals { terminals })) => terminals,
        Ok(_) => return Listed::default(),
        Err(error) => {
            log::warn!("couldn't list the running terminals before quitting: {error}");
            return Listed::default();
        }
    };
    let mut found = Listed::default();
    for summary in records {
        if summary.record.exit.is_none() {
            found.running.push(summary.record.name);
        }
        found.handles.push(summary.record.handle);
    }
    found.running.sort();
    found
}

/// Closes the terminals rather than only stopping their daemon, whose shells would run again at
/// the next launch, as after a restart, then stops the daemon; stops the agent host, which stops
/// each chat's turn and ends what it runs in the background; then quits. A close is answered
/// before its program has gone, and stopping the daemon then would keep the terminal, so this
/// waits for the list to empty, for as long as the daemon gives a program to end.
pub(crate) fn stop_then_quit(running: Running, cx: &mut App) {
    let Running {
        terminals,
        handles,
        host,
    } = running;
    let executor = cx.background_executor().clone();
    let ending = cx.background_spawn(async move {
        let Some(client) = terminals else {
            return;
        };
        close_all(&client, handles);
        let given_up = Instant::now() + ENDING;
        while !listed(&client).handles.is_empty() && Instant::now() < given_up {
            executor.timer(Duration::from_millis(50)).await;
        }
        if let Err(error) = client.shutdown() {
            log::warn!("couldn't stop the terminal daemon: {error}");
        }
    });
    let stopping = cx.background_spawn(async move {
        let stopped = host.map_or(Ok(()), |host| host.stop_for_good());
        if let Err(error) = stopped {
            log::warn!("couldn't stop the agent host: {error}");
        }
    });
    cx.spawn(async move |cx| {
        ending.await;
        stopping.await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Asks over the window, or quits with no window to ask in.
fn ask(running: Running, listed: Listed, cx: &mut App) {
    over_window(cx, move |window, cx| {
        let Some(window) = window else {
            return cx.quit();
        };
        let dialog = QuitDialog {
            running: listed.running,
            chats: listed.chats,
            remember: false,
            end: Some(Box::new(move |cx| stop_then_quit(running, cx))),
        };
        (window.update(cx, |_, window, cx| {
            modal::open(WIDTH, HEIGHT, window, cx, |_, _| dialog);
        }))
        .ok();
    });
}

/// Runs `asking` with the main window, opening it again first if it was closed: with none, if
/// it can't be opened.
fn over_window(cx: &mut App, asking: impl FnOnce(Option<AnyWindowHandle>, &mut App) + 'static) {
    if let Some((window, _)) = crate::control::front_shell(cx) {
        return asking(Some(window), cx);
    }
    crate::reopen_main_window(cx, move |opened, cx| {
        if let Err(error) = opened {
            log::warn!("couldn't open the window to ask in: {error:#}");
        }
        let window = crate::control::main_shell(cx).map(|(window, _)| window);
        asking(window, cx);
    });
}

/// How long a program gets to end: a little over the daemon's grace (`CLOSE_GRACE`).
const ENDING: Duration = Duration::from_secs(6);
