//! A terminal Add Server over SSH shows (`docs/remote.md` 10.2): one the sheet opens in its
//! host's daemon, of no worktree, so no tab ever adopts it (`terminals/restore.rs` gives tabs to a
//! host's terminals of a checkout alone), and shows with the view and the look the panes use.
//! The sheet holds it from the open on; let go of, it's closed in its daemon, its program ended,
//! so none is left running unseen. An open the sheet let go of before its daemon answered is
//! closed as the answer comes: what the daemon opened is held from its answer on, by the sheet
//! while it waits for it and else by nobody, which closes it.

use std::sync::Arc;

use futures::channel::oneshot;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Div, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use koyo_term::{Source, TermClient, TerminalEvent, TerminalView};
use koyo_term_control::{Naming, OpenRequest, RequestBody, ResponseBody, TerminalRecord};

use super::AddHost;
use crate::blocking::{self, Blocking};
use crate::theme::{self, Palette};

/// How much of the terminal the veil under what covers it hides.
const VEIL: f32 = 0.88;

/// A terminal the sheet shows: asked of its daemon, then open and shown.
pub(super) enum Held {
    /// Its daemon hasn't answered the open of the terminal asked for as `name`; what it answers
    /// goes to the sheet while the task waiting for it is held.
    Opening { name: String, _answer: Task<()> },
    Shown(Shown),
}

/// A terminal the sheet shows open.
pub(super) struct Shown {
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
        let ending = blocking::thread("koyo-enrolment-end", move |_| {
            let close = RequestBody::Close {
                handle: handle.clone(),
                force: true,
            };
            if let Err(error) = client.request(close) {
                log::warn!("remote access: couldn't end the enrolment's {handle}: {error}");
            }
        });
        if let Err(error) = ending {
            log::warn!("remote access: couldn't end an enrolment's terminal: {error}");
        }
    }
}

impl Held {
    /// Asks `client`'s daemon for the terminal `request` opens, on a thread of its own: its
    /// answer goes to the sheet while this waits for it, and is let go of, which closes it, once
    /// nothing does.
    pub(super) fn open(
        client: Arc<TermClient>,
        request: OpenRequest,
        window: &mut Window,
        cx: &mut Context<AddHost>,
    ) -> Held {
        let name = match &request.name {
            Naming::Exactly(name) | Naming::After(name) => name.clone(),
            Naming::Shell => String::new(),
        };
        let (answer, answered) = oneshot::channel();
        let asking = blocking::thread("koyo-enrolment-open", move |may| {
            drop(answer.send(Opened::open(client, request, may)));
        });
        if let Err(error) = asking {
            log::warn!("remote access: couldn't ask for an enrolment's terminal: {error}");
        }
        let waiting = cx.spawn_in(window, async move |this, cx| {
            let opened = answered
                .await
                .unwrap_or_else(|_| Err("Couldn't open the terminal.".to_owned()));
            (this.update_in(cx, |this, window, cx| this.opened(opened, window, cx))).ok();
        });
        Held::Opening {
            name,
            _answer: waiting,
        }
    }

    /// Whether its program runs, or will once it's open.
    pub(super) fn running(&self) -> bool {
        match self {
            Held::Opening { .. } => true,
            Held::Shown(shown) => shown.running,
        }
    }

    /// Its name: as its daemon gave it, else as it was asked for.
    pub(super) fn name(&self, cx: &gpui_kit::App) -> String {
        match self {
            Held::Opening { name, .. } => name.clone(),
            Held::Shown(shown) => shown.view.read(cx).name().to_owned(),
        }
    }

    /// The view, framed as a pane's; while it opens, the frame. `over` covers it, on a veil of
    /// the sheet's own colour that what the terminal said shows through faintly, and takes the
    /// pointer from it.
    pub(super) fn element(&self, over: Option<Div>, p: Palette) -> AnyElement {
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

impl AddHost {
    /// The daemon answered the open of the terminal the sheet waits for: it's shown, given the
    /// keyboard; or, not opened, the sheet says why and takes its program as ended.
    fn opened(
        &mut self,
        opened: Result<Opened, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opened = match opened {
            Ok(opened) => opened,
            Err(why) => {
                self.terminal = None;
                self.said = Some(why.into());
                return self.terminal_ended(cx);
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
        let events = cx.subscribe(&view, |this, _, event, cx| {
            if let TerminalEvent::Exited(_) | TerminalEvent::Closed = event {
                if let Some(Held::Shown(shown)) = &mut this.terminal {
                    shown.running = false;
                }
                this.terminal_ended(cx);
            }
        });
        self.terminal = Some(Held::Shown(Shown {
            view,
            running: true,
            _opened: opened,
            _events: events,
        }));
        cx.notify();
    }
}
