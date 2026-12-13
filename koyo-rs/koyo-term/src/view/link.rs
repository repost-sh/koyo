//! The view's link to its terminal: opened in the daemon if need be, attached with the size
//! its first layout gives, its VT thread started and listened to, and the daemon told of
//! each size the grid is laid out at, as it goes: a pane dragged resizes the program at every
//! frame, as a terminal window does. A connection lost leaves the view offline with its VT
//! thread, which attaches again from where its engine is once the client reaches the daemon
//! again: at once for the app's own, which it starts, and for a host's once it's back. A
//! terminal whose program ended with the daemon it ran under can't be attached until it's run
//! again, as whoever ran it may: the view attaches to it afresh once the daemon says so.

use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;
use gpui_kit::{AppContext as _, Context};
use koyo_term_control::{
    AttachMode, ClientError, ErrorCode, EventKind, Handle, OpenRequest, RequestBody,
    ResponseBody, Size, clamp_pin_cells,
};

use super::{Link, TerminalEvent, TerminalView};
use koyo_term_session::client::{Notice, TermClient};
use crate::element::Grid;
use koyo_term_session::vt::{Command, Update, Vt};

/// What's to be sent the daemon next, whether a send is under way, and what was sent last:
/// at most one send is under way, so what's asked for as a pane or a grip is dragged goes at
/// every frame the daemon keeps up with, and what's asked for last goes last; what was sent
/// last isn't sent again, unless it failed.
pub(super) struct Latest<T> {
    wanted: Option<T>,
    sending: bool,
    pub(super) sent: Option<T>,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Latest {
            wanted: None,
            sending: false,
            sent: None,
        }
    }
}

impl TerminalView {
    pub(super) fn open(client: Arc<TermClient>, request: OpenRequest, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let opened = cx
                .background_spawn(async move { client.request(RequestBody::Open(request)) })
                .await;
            this.update(cx, |this, cx| this.opened(opened, cx)).ok();
        })
        .detach();
    }

    fn opened(&mut self, opened: Result<ResponseBody, ClientError>, cx: &mut Context<Self>) {
        let record = match opened {
            Ok(ResponseBody::Opened { terminal, .. }) => terminal,
            Ok(_) => {
                self.link =
                    Link::Failed("The daemon answered the open with something else.".into());
                return cx.notify();
            }
            Err(error) => return self.unlinked(error, None, "open", cx),
        };
        self.handle = Some(record.handle.clone());
        self.request = None;
        self.name.clone_from(&record.name);
        self.exited = record.exit;
        self.link = Link::Waiting;
        self.told_title = None;
        cx.emit(TerminalEvent::Opened(record));
        if let Some(grid) = self.fill.get() {
            self.attach(size_of(grid), None, cx);
        }
    }

    /// The element laid the grid out anew at the person's font: attach with it, or tell the
    /// daemon, which keeps it for when the terminal isn't pinned.
    pub(crate) fn grid_changed(&mut self, grid: Grid, cx: &mut Context<Self>) {
        let size = size_of(grid);
        log::debug!("{}: laid out {}x{}", self.name, size.cols, size.rows);
        match self.link {
            Link::Waiting => self.attach(size, None, cx),
            Link::Attached { .. } => self.send_size(size, cx),
            Link::Opening
            | Link::Attaching { .. }
            | Link::Offline { .. }
            | Link::Ended
            | Link::Mismatch(_)
            | Link::Replacing
            | Link::Failed(_) => {}
        }
    }

    /// Tells the daemon of `size` now, or, while it's being told of another, once that's
    /// answered: whichever size is the latest then, unless it's the one sent last.
    fn send_size(&mut self, size: Size, cx: &mut Context<Self>) {
        let request = |handle, size| RequestBody::Resize { handle, size };
        let failed = |_: &mut Self, _, _: &mut Context<Self>| {};
        self.send_latest(size, |this| &mut this.resize, request, failed, "resize", cx);
    }

    /// Sends the daemon `value` now, or, while the last is being sent, once that's answered:
    /// whichever is the latest then, unless it's the one sent last. `latest` is where it
    /// waits, `request` makes what's sent of it, `failed` hears of one that didn't go
    /// through, which is sent again when it's asked for again, and `what` says what a
    /// failure couldn't do.
    pub(super) fn send_latest<T: Copy + PartialEq + 'static>(
        &mut self,
        value: T,
        latest: fn(&mut Self) -> &mut Latest<T>,
        request: fn(Handle, T) -> RequestBody,
        failed: fn(&mut Self, T, &mut Context<Self>),
        what: &'static str,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let pending = latest(self);
        pending.wanted = Some(value);
        if pending.sending {
            return;
        }
        pending.sending = true;
        let client = Arc::clone(&self.client);
        cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, _| {
                    let pending = latest(this);
                    let wanted =
                        (pending.wanted.take()).filter(|value| pending.sent != Some(*value));
                    pending.sending = wanted.is_some();
                    pending.sent = wanted.or(pending.sent);
                    wanted
                });
                let Ok(Some(value)) = next else {
                    break;
                };
                let (client, body) = (Arc::clone(&client), request(handle.clone(), value));
                let sent = cx
                    .background_spawn(async move { client.request(body) })
                    .await;
                if let Err(error) = sent {
                    log::warn!("couldn't {what} the terminal: {error}");
                    let heard = this.update(cx, |this, cx| {
                        let pending = latest(this);
                        if pending.sent == Some(value) {
                            pending.sent = None;
                        }
                        failed(this, value, cx);
                    });
                    if heard.is_err() {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    /// Attaches at `size`, carrying on with `vt`, the VT thread of the attach before, from
    /// where its engine is. What the daemon says is heard from before the attach is asked, so a
    /// terminal refused as ended is followed from its answer on (`ended`).
    fn attach(&mut self, size: Size, vt: Option<Vt>, cx: &mut Context<Self>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let since = vt.as_ref().and_then(Vt::offset);
        log::debug!(
            "{}: attaching {handle} at {}x{} from {since:?}",
            self.name,
            size.cols,
            size.rows
        );
        self.link = Link::Attaching { vt };
        self.resize.sent = Some(size);
        let client = Arc::clone(&self.client);
        let heard = (handle.clone(), client.subscribe());
        cx.spawn(async move |this, cx| {
            let attached = cx
                .background_spawn(async move {
                    client.attach(&handle, size, AttachMode::Control, since)
                })
                .await;
            this.update(cx, |this, cx| this.attached(attached, heard, cx)).ok();
        })
        .detach();
    }

    fn attached(
        &mut self,
        attached: Result<koyo_term_session::client::Attachment, ClientError>,
        heard: (Handle, UnboundedReceiver<Notice>),
        cx: &mut Context<Self>,
    ) {
        let kept = match std::mem::replace(&mut self.link, Link::Waiting) {
            Link::Attaching { vt } => vt,
            _ => None,
        };
        let attachment = match attached {
            Ok(attachment) => attachment,
            Err(ClientError::Protocol(error)) if error.code == ErrorCode::Exited => {
                return self.ended(heard, cx);
            }
            Err(error) => return self.unlinked(error, kept, "attach", cx),
        };
        self.exited = attachment.record.exit;
        self.sized(attachment.record.size, attachment.record.pinned.clone(), cx);
        let index = attachment.index;
        let vt = match kept {
            Some(vt) => {
                vt.send(Command::Reattach {
                    index,
                    connection: attachment.connection,
                    stream: attachment.stream,
                });
                vt
            }
            None => match self.start_vt(attachment, cx) {
                Ok(vt) => vt,
                Err(error) => {
                    self.link = Link::Failed(
                        format!("Couldn't start the terminal's thread: {error}").into(),
                    );
                    return cx.notify();
                }
            },
        };
        vt.send(Command::Colors {
            foreground: self.look.foreground,
            background: self.look.background,
        });
        vt.send(Command::OptionAsAlt(self.option_as_alt));
        vt.send(Command::Seen(self.seen));
        self.link = Link::Attached { vt, index };
        cx.notify();
    }

    /// A VT thread for the terminal `attachment` attached, listened to from now on.
    fn start_vt(
        &mut self,
        attachment: koyo_term_session::client::Attachment,
        cx: &mut Context<Self>,
    ) -> std::io::Result<Vt> {
        let (updates, mut received) = futures::channel::mpsc::unbounded();
        let vt = Vt::start(
            &self.name,
            attachment.index,
            attachment.connection,
            attachment.stream,
            updates,
        )?;
        self.updates = Some(cx.spawn(async move |this, cx| {
            while let Some(update) = received.next().await {
                if this
                    .update(cx, |this, cx| this.on_update(update, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
        Ok(vt)
    }

    /// The daemon couldn't do what was asked, `what`: the view waits offline, with `vt` if it
    /// was attached before, for the daemon to be reachable; or says what's wrong.
    fn unlinked(&mut self, error: ClientError, vt: Option<Vt>, what: &str, cx: &mut Context<Self>) {
        log::warn!("couldn't {what} the terminal {}: {error}", self.name);
        match error {
            ClientError::Offline(_) => return self.offline(vt, cx),
            ClientError::Behind(behind) => {
                self.link = Link::Mismatch(Some(behind.clone()));
                cx.emit(TerminalEvent::Behind(behind));
            }
            ClientError::OtherBuild(_) => self.link = Link::Mismatch(None),
            error => {
                self.link = Link::Failed(format!("Couldn't {what} the terminal: {error}").into());
            }
        }
        cx.notify();
    }

    /// The daemon can't be reached: the view keeps `vt` and the frame it last drew, has the
    /// client reach the daemon again, and attaches again once a connection is made, by this
    /// or anything else that asks the daemon. A daemon reached that can't serve the view
    /// says so as the attach fails.
    fn offline(&mut self, vt: Option<Vt>, cx: &mut Context<Self>) {
        self.link = Link::Offline { vt };
        cx.notify();
        let client = Arc::clone(&self.client);
        let mut notices = client.subscribe();
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let reached = cx.background_spawn(async move { client.reach() }).await;
            let again = !matches!(reached, Err(ClientError::Offline(_)))
                || loop {
                    match notices.next().await {
                        Some(Notice::Reachable) => break true,
                        Some(_) => {}
                        None => break false,
                    }
                };
            if again {
                this.update(cx, TerminalView::reachable).ok();
            }
        }));
    }

    /// A connection was made: an offline view attaches again from where it was, or opens its
    /// terminal again when it never had it.
    fn reachable(&mut self, cx: &mut Context<Self>) {
        let Link::Offline { vt } = std::mem::replace(&mut self.link, Link::Waiting) else {
            return;
        };
        self.waiting = None;
        match (&self.handle, self.fill.get()) {
            (Some(_), Some(grid)) => self.attach(size_of(grid), vt, cx),
            (Some(_), None) => {}
            (None, _) => self.link_again(cx),
        }
        cx.notify();
    }

    /// The daemon answered the attach of terminal `handle` saying its program ended with the
    /// daemon it ran under: the view shows the terminal as it last was, which the terminal's bar
    /// says ended, until `notices`, heard since before the attach was asked, say the terminal
    /// opened again, or the connection they came on ended, which may have missed it; then it
    /// attaches afresh, as the terminal's output starts over when it runs again.
    fn ended(
        &mut self,
        (handle, mut notices): (Handle, UnboundedReceiver<Notice>),
        cx: &mut Context<Self>,
    ) {
        self.link = Link::Ended;
        cx.notify();
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let again = loop {
                match notices.next().await {
                    Some(Notice::Event(event))
                        if event.handle == handle
                            && matches!(event.kind, EventKind::Opened { .. }) =>
                    {
                        break true;
                    }
                    Some(Notice::Disconnected) => break true,
                    Some(_) => {}
                    None => break false,
                }
            };
            if again {
                this.update(cx, TerminalView::run_again).ok();
            }
        }));
    }

    /// The terminal that ended with its daemon runs again, or may: the view attaches to it
    /// afresh, from a snapshot, once its first layout gives the size.
    fn run_again(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        self.link = Link::Waiting;
        if let Some(grid) = self.fill.get() {
            self.attach(size_of(grid), None, cx);
        }
        cx.notify();
    }

    /// Whether a person can see the view: out of sight, its VT thread takes the output in and
    /// makes no frames of it, so the view is drawn as it is once it's seen again. Its title
    /// comes from the daemon meanwhile.
    pub fn set_seen(&mut self, seen: bool) {
        self.seen = seen;
        self.send(Command::Seen(seen));
    }

    /// What the notice's button does: asks the app to replace its own daemon, another
    /// build's, which then has the view try again (`TerminalEvent::ReplaceDaemon`).
    pub fn replace_daemon(&mut self, cx: &mut Context<Self>) {
        if !self.is_other_build() {
            return;
        }
        self.link = Link::Replacing;
        cx.emit(TerminalEvent::ReplaceDaemon);
        cx.notify();
    }

    /// The app couldn't replace its daemon of another build: the view says so.
    pub fn replace_failed(&mut self, error: &ClientError, cx: &mut Context<Self>) {
        if matches!(self.link, Link::Replacing) {
            self.link =
                Link::Failed(format!("Couldn't stop the other build's terminals: {error}").into());
            cx.notify();
        }
    }

    /// Opens or attaches again, once the daemon that couldn't serve the view was replaced.
    pub fn try_again(&mut self, cx: &mut Context<Self>) {
        if matches!(self.link, Link::Mismatch(_) | Link::Replacing) {
            self.link_again(cx);
        }
    }

    fn link_again(&mut self, cx: &mut Context<Self>) {
        match (&self.handle, self.request.clone()) {
            (Some(_), _) => {
                self.link = Link::Waiting;
                if let Some(grid) = self.fill.get() {
                    self.attach(size_of(grid), None, cx);
                }
            }
            (None, Some(request)) => {
                self.link = Link::Opening;
                Self::open(Arc::clone(&self.client), *request, cx);
            }
            (None, None) => self.link = Link::Failed("There's no terminal to open again.".into()),
        }
        cx.notify();
    }

    /// Says the terminal's title, from a frame or the daemon's word, when it isn't the one said
    /// last: a program out of sight that sets its title over and over wakes nothing.
    fn retitle(&mut self, title: &str, cx: &mut Context<Self>) {
        if self.told_title.as_deref() != Some(title) {
            self.told_title = Some(title.to_owned());
            cx.emit(TerminalEvent::Title(title.to_owned()));
        }
    }

    pub(super) fn on_update(&mut self, update: Update, cx: &mut Context<Self>) {
        log::trace!("{}: {update:?}", self.name);
        match update {
            Update::Frame => {
                if let Link::Attached { vt, .. } = &self.link
                    && let Some(frame) = vt.take_frame()
                {
                    self.retitle(&frame.title, cx);
                    self.frame = Some(frame);
                    self.frame_under_pointer(cx);
                    cx.notify();
                }
            }
            Update::Event(kind) => match *kind {
                EventKind::Exited { exit } => {
                    self.exited = Some(exit);
                    cx.emit(TerminalEvent::Exited(exit));
                    cx.notify();
                }
                EventKind::Spawned { .. } => {
                    self.exited = None;
                    cx.notify();
                }
                EventKind::Closed => cx.emit(TerminalEvent::Closed),
                EventKind::Bell => cx.emit(TerminalEvent::Bell),
                EventKind::Title { title } => self.retitle(&title, cx),
                EventKind::Size { size, pinned } => self.sized(size, pinned, cx),
                EventKind::Refused { error } => {
                    log::info!("{}: input refused: {}", self.name, error.message);
                }
                _ => {}
            },
            Update::Lagging => {}
            Update::Disconnected => match std::mem::replace(&mut self.link, Link::Waiting) {
                Link::Attached { vt, .. } => self.offline(Some(vt), cx),
                other => self.link = other,
            },
        }
    }
}

/// The size the daemon is told for a grid: its cells, each side within `PIN_CELLS`, which the
/// daemon holds every size to, and a cell in device pixels. A pane narrower or shorter than two
/// cells shows the corner of a terminal of two.
fn size_of(grid: Grid) -> Size {
    let (cols, rows) = clamp_pin_cells(grid.cols, grid.rows);
    Size {
        cols,
        rows,
        cell_width_px: (f32::from(grid.metrics.cell_width) * grid.scale).round() as u32,
        cell_height_px: (f32::from(grid.metrics.cell_height) * grid.scale).round() as u32,
    }
}
