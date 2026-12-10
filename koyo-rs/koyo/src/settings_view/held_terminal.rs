//! A terminal a sheet shows (`docs/remote.md` 10.2): Add Server over SSH's enrolment, Add
//! Account's `claude setup-token`. One the sheet opens in its host's daemon, of no worktree, so no
//! tab ever adopts it (`terminals/restore.rs` gives tabs to a host's terminals of a checkout
//! alone), and shows with the view and the look the panes use. The sheet holds it from the open
//! on; let go of, it's closed in its daemon, its program ended, so none is left running unseen,
//! and its daemon keeps nothing of what it printed. An open the sheet let go of before its daemon
//! answered is closed as the answer comes: what the daemon opened is held from its answer on, by
//! the sheet while it waits for it and else by nobody, which closes it. Also what such a sheet
//! shares: where a terminal of this Mac's runs, the question it asks before it closes while the
//! terminal's program runs, and the check it says it's done with.

use std::path::PathBuf;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Div, Entity, Focusable as _,
    FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    Styled as _, Subscription, Task, Window, div, px,
};
use koyo_term::{Source, TermClient, TerminalEvent, TerminalView};
use koyo_term_control::{Naming, OpenRequest, RequestBody, ResponseBody, TerminalRecord};

use crate::blocking::{self, Blocking};
use crate::hosts::{Host, Hosts};
use crate::modal::{self, Button, Tone};
use crate::place::HostId;
use crate::shell::icon;
use crate::theme::{self, Palette};

/// How wide a sheet that shows a terminal is.
pub(crate) const WIDTH: f32 = 720.;
/// How much of the terminal the veil under what covers it hides.
const VEIL: f32 = 0.88;
/// How large the check is that says a sheet is done.
const CHECK: f32 = 36.;

/// A sheet that shows a terminal: where its daemon's answer goes, and what hears that its program
/// ended.
pub(crate) trait Holds: Sized + 'static {
    /// The terminal it shows.
    fn held(&mut self) -> &mut Option<Held>;
    /// The terminal shown says its program ended; or, `why` saying why, it didn't open.
    fn ended(&mut self, why: Option<SharedString>, cx: &mut Context<Self>);
}

/// A terminal a sheet shows: asked of its daemon, then open and shown.
pub(crate) enum Held {
    /// Its daemon hasn't answered the open of the terminal asked for as `name`; what it answers
    /// goes to the sheet while the task waiting for it is held.
    Opening { name: String, _answer: Task<()> },
    Shown(Shown),
}

/// A terminal a sheet shows open.
pub(crate) struct Shown {
    view: Entity<TerminalView>,
    /// Whether its program runs.
    running: bool,
    _opened: Opened,
    _events: Subscription,
}

/// A terminal its daemon opened, which is closed there, its program ended, as it's let go of.
struct Opened {
    client: Arc<TermClient>,
    record: Box<TerminalRecord>,
}

impl Opened {
    /// The terminal `request` opens with `client`, as its daemon answers; why not, a sentence.
    fn open(
        client: Arc<TermClient>,
        request: OpenRequest,
        _: Blocking<'_>,
    ) -> Result<Opened, String> {
        match client.request(RequestBody::Open(request)) {
            Ok(ResponseBody::Opened { terminal, .. }) => Ok(Opened {
                client,
                record: terminal,
            }),
            Ok(other) => Err(format!("Its daemon answered the open with {other:?}.")),
            Err(error) => Err(format!("Couldn't open the terminal: {error}")),
        }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        let client = Arc::clone(&self.client);
        let handle = self.record.handle.clone();
        let ending = blocking::thread("koyo-sheet-terminal-end", move |_| {
            let close = RequestBody::Close {
                handle: handle.clone(),
                force: true,
            };
            if let Err(error) = client.request(close) {
                log::warn!("couldn't end a sheet's {handle}: {error}");
            }
        });
        if let Err(error) = ending {
            log::warn!("couldn't end a sheet's terminal: {error}");
        }
    }
}

impl Held {
    /// Asks `client`'s daemon for the terminal `request` opens, on a thread of its own: its
    /// answer goes to the sheet while this waits for it, and is let go of, which closes it, once
    /// nothing does.
    pub(crate) fn open<T: Holds>(
        client: Arc<TermClient>,
        request: OpenRequest,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Held {
        let name = match &request.name {
            Naming::Exactly(name) | Naming::After(name) => name.clone(),
            Naming::Shell => String::new(),
        };
        let (answer, answered) = oneshot::channel();
        let asking = blocking::thread("koyo-sheet-terminal-open", move |may| {
            drop(answer.send(Opened::open(client, request, may)));
        });
        if let Err(error) = asking {
            log::warn!("couldn't ask for a sheet's terminal: {error}");
        }
        let waiting = cx.spawn_in(window, async move |this, cx| {
            let opened = answered
                .await
                .unwrap_or_else(|_| Err("Couldn't open the terminal.".to_owned()));
            (this.update_in(cx, |this, window, cx| opened_in(this, opened, window, cx))).ok();
        });
        Held::Opening {
            name,
            _answer: waiting,
        }
    }

    /// A terminal's frame, empty, as while one opens: what a visual check draws a sheet over.
    #[cfg(feature = "visual-check")]
    pub(crate) fn frame() -> Held {
        Held::Opening {
            name: String::new(),
            _answer: Task::ready(()),
        }
    }

    /// Whether its program runs, or will once it's open.
    pub(crate) fn running(&self) -> bool {
        match self {
            Held::Opening { .. } => true,
            Held::Shown(shown) => shown.running,
        }
    }

    /// Its name: as its daemon gave it, else as it was asked for.
    pub(crate) fn name(&self, cx: &App) -> String {
        match self {
            Held::Opening { name, .. } => name.clone(),
            Held::Shown(shown) => shown.view.read(cx).name().to_owned(),
        }
    }

    /// The view, framed as a pane's; while it opens, the frame. `over` covers it, on a veil of
    /// the sheet's own colour that what the terminal said shows through faintly, and takes the
    /// pointer from it.
    pub(crate) fn element(&self, over: Option<Div>, p: Palette) -> AnyElement {
        let frame = div()
            .relative()
            .flex_1()
            .min_h_0()
            .rounded(px(6.))
            .overflow_hidden()
            .border_1()
            .border_color(p.hairline);
        let frame = match self {
            Held::Opening { .. } => frame,
            Held::Shown(shown) => frame.child(shown.view.clone()),
        };
        let veil = p.floating().opacity(VEIL);
        frame
            .children(over.map(|over| div().absolute().inset_0().occlude().bg(veil).child(over)))
            .into_any_element()
    }
}

/// The daemon answered the open of the terminal `sheet` waits for: it's shown, given the
/// keyboard; or, not opened, the sheet hears why and takes its program as ended.
fn opened_in<T: Holds>(
    sheet: &mut T,
    opened: Result<Opened, String>,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let opened = match opened {
        Ok(opened) => opened,
        Err(why) => {
            *sheet.held() = None;
            return sheet.ended(Some(why.into()), cx);
        }
    };
    let look = theme::terminal::look(theme::palette(cx));
    let source = Source::Existing {
        handle: opened.record.handle.clone(),
        name: opened.record.name.clone(),
        name_from: opened.record.name_from,
    };
    let client = Arc::clone(&opened.client);
    let view = cx.new(|cx| TerminalView::new(client, source, look, window, cx));
    view.focus_handle(cx).focus(window, cx);
    let events = cx.subscribe(&view, |sheet: &mut T, _, event, cx| {
        if let TerminalEvent::Exited(_) | TerminalEvent::Closed = event {
            if let Some(Held::Shown(shown)) = sheet.held() {
                shown.running = false;
            }
            sheet.ended(None, cx);
        }
    });
    *sheet.held() = Some(Held::Shown(Shown {
        view,
        running: true,
        _opened: opened,
        _events: events,
    }));
    cx.notify();
}

/// This Mac's terminals, and its home, where a sheet runs a terminal of this Mac's; why not, as
/// the sheet says it.
pub(crate) fn this_mac(cx: &App) -> Result<(Arc<TermClient>, PathBuf), SharedString> {
    let client = Hosts::global(cx).get(&HostId::This).and_then(Host::terminals).cloned();
    match (client, dirs::home_dir()) {
        (Some(client), Some(home)) => Ok((client, home)),
        _ => Err("Koyo's terminals aren't running on this Mac.".into()),
    }
}

/// The footer of a sheet asked whether to close though its terminal's program, `running`, runs:
/// the question; Cancel, its button the first of `ids`, which `keeps` the sheet; and Close, the
/// second, which closes it and so ends the program.
pub(crate) fn asked_to_close(
    running: &str,
    ids: [&'static str; 2],
    keeps: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    p: Palette,
) -> Div {
    let [keep, end] = ids;
    let asked = format!("{running} is still running. Closing ends what's running.");
    modal::footer(Some(asked.into()), p)
        .child(Button::new(keep, "Cancel", Tone::Plain).on_click(keeps))
        .child(
            Button::new(end, "Close", Tone::Danger)
                .on_click(|_, window, cx| modal::dismiss(window, cx)),
        )
}

/// What a sheet did, said as the success it is: a green check, the first of `said` under it, and
/// under that the rest, smaller. It covers the terminal that did it, or stands where a terminal
/// would.
pub(crate) fn done(said: impl IntoIterator<Item = String>, p: Palette) -> Div {
    let mut said = said.into_iter();
    div()
        .debug_selector(|| "sheet-done".into())
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .child(icon(IconName::CircleCheck, CHECK).text_color(p.added))
        .children(said.next().map(|first| {
            div()
                .pt(px(4.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text)
                .child(first)
        }))
        .children(said.map(|line| div().text_sm().text_color(p.muted).child(line)))
}
