//! The session's calls, one a method, each waiting for its answer.

use koyo_proto::term::v1 as pb;

use super::{ClientError, Connection};
use koyo_rpc::call::required;
use crate::log::{LogKind, LogRead};
use crate::protocol::{
    Diagnostics, LogFrom, OpenRequest, ScreenRead, SendRequest, Signal, StreamRead,
    WorktreeSummary,
};
use crate::terminal::{
    Control, Handle, Pinned, Selector, Size, Status, TerminalRecord, TerminalSummary,
};
use crate::theme::Theme;

impl Connection {
    /// The worktrees that have terminals.
    pub fn list_worktrees(&self) -> Result<Vec<WorktreeSummary>, ClientError> {
        let listed = self.call(pb::ListWorktreesRequest {}, |mut rpc, request| async move {
            rpc.list_worktrees(request).await
        })?;
        Ok(listed
            .worktrees
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?)
    }

    /// The terminals of `worktree`, or every one when it's `None`, of the statuses given when
    /// any are.
    pub fn list_terminals(
        &self,
        worktree: Option<&Selector>,
        status: &[Status],
    ) -> Result<Vec<TerminalSummary>, ClientError> {
        let request = pb::ListTerminalsRequest {
            worktree: worktree.map(Into::into),
            status: status
                .iter()
                .map(|status| pb::Status::from(*status).into())
                .collect(),
        };
        let listed = self.call(request, |mut rpc, request| async move {
            rpc.list_terminals(request).await
        })?;
        Ok(listed
            .terminals
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?)
    }

    /// Finds or makes the terminal `open` asks for: it, and whether it was there already.
    pub fn open(&self, open: &OpenRequest) -> Result<(TerminalRecord, bool), ClientError> {
        let request = pb::OpenRequest::from(open);
        let opened = self.call(request, |mut rpc, request| async move { rpc.open(request).await })?;
        let terminal = required(opened.terminal, "terminal")?.try_into()?;
        Ok((terminal, opened.existed))
    }

    /// Pins `handle` at `cells`, columns and rows, for every viewer while this session lasts,
    /// or with `None` lets it go: its size after, and the pin.
    pub fn pin(
        &self,
        handle: &Handle,
        cells: Option<(u16, u16)>,
    ) -> Result<(Size, Option<Pinned>), ClientError> {
        let request = pb::PinRequest {
            handle: handle.0.clone(),
            cells: cells.map(|(cols, rows)| pb::Cells {
                cols: cols.into(),
                rows: rows.into(),
            }),
        };
        let pinned = self.call(request, |mut rpc, request| async move { rpc.pin(request).await })?;
        let size = required(pinned.size, "size")?.try_into()?;
        Ok((size, pinned.pinned.map(TryInto::try_into).transpose()?))
    }

    /// Renames, retitles or relabels `handle`, what's `Some` of the three.
    pub fn rename(
        &self,
        handle: &Handle,
        name: Option<String>,
        title: Option<String>,
        labels: Option<Vec<String>>,
    ) -> Result<(), ClientError> {
        let request = pb::RenameRequest {
            handle: handle.0.clone(),
            name,
            title,
            labels: labels.map(|labels| pb::Labels { labels }),
        };
        self.call(request, |mut rpc, request| async move { rpc.rename(request).await })?;
        Ok(())
    }

    /// Sends `signal` to `handle`'s program.
    pub fn signal(&self, handle: &Handle, signal: Signal) -> Result<(), ClientError> {
        let request = pb::SignalRequest {
            handle: handle.0.clone(),
            signal: pb::Signal::from(signal).into(),
        };
        self.call(request, |mut rpc, request| async move { rpc.signal(request).await })?;
        Ok(())
    }

    /// Ends `handle`'s program and forgets it.
    pub fn close_terminal(&self, handle: &Handle) -> Result<(), ClientError> {
        let request = pb::CloseRequest {
            handle: handle.0.clone(),
        };
        self.call(request, |mut rpc, request| async move { rpc.close(request).await })?;
        Ok(())
    }

    /// Takes control of `handle`: control after.
    pub fn claim(
        &self,
        handle: &Handle,
        takeover: bool,
        reason: Option<String>,
    ) -> Result<Control, ClientError> {
        let request = pb::ClaimRequest {
            handle: handle.0.clone(),
            takeover,
            reason,
        };
        let claimed = self.call(request, |mut rpc, request| async move {
            rpc.claim(request).await
        })?;
        Ok(required(claimed.control, "control")?.try_into()?)
    }

    /// Gives control of `handle` up: control after.
    pub fn release(&self, handle: &Handle) -> Result<Control, ClientError> {
        let request = pb::ReleaseRequest {
            handle: handle.0.clone(),
        };
        let released = self.call(request, |mut rpc, request| async move {
            rpc.release(request).await
        })?;
        Ok(required(released.control, "control")?.try_into()?)
    }

    /// Extends this session's lease of `handle`: control after.
    pub fn renew(&self, handle: &Handle) -> Result<Control, ClientError> {
        let request = pb::RenewRequest {
            handle: handle.0.clone(),
        };
        let renewed = self.call(request, |mut rpc, request| async move {
            rpc.renew(request).await
        })?;
        Ok(required(renewed.control, "control")?.try_into()?)
    }

    /// Writes to a terminal as typing does: how many bytes.
    pub fn send(&self, send: &SendRequest) -> Result<u32, ClientError> {
        let request = pb::SendRequest::from(send);
        let written = self.call(request, |mut rpc, request| async move {
            rpc.send(request).await
        })?;
        Ok(written.bytes)
    }

    /// `handle`'s screen as text.
    pub fn read_screen(&self, handle: &Handle) -> Result<ScreenRead, ClientError> {
        let request = pb::ReadScreenRequest {
            handle: handle.0.clone(),
        };
        let screen = self.call(request, |mut rpc, request| async move {
            rpc.read_screen(request).await
        })?;
        Ok(screen.try_into()?)
    }

    /// `handle`'s output as text, from `since` on, else its newest `max_bytes`.
    pub fn read_stream(
        &self,
        handle: &Handle,
        since: Option<u64>,
        max_bytes: Option<u32>,
    ) -> Result<StreamRead, ClientError> {
        let request = pb::ReadStreamRequest {
            handle: handle.0.clone(),
            since,
            max_bytes,
        };
        let read = self.call(request, |mut rpc, request| async move {
            rpc.read_stream(request).await
        })?;
        Ok(read.into())
    }

    /// Tells the daemon this session's theme.
    pub fn set_theme(&self, theme: Theme) -> Result<(), ClientError> {
        let request = pb::SetThemeRequest {
            theme: Some(theme.into()),
        };
        self.call(request, |mut rpc, request| async move { rpc.set_theme(request).await })?;
        Ok(())
    }

    /// The complete lines of `handle`'s log `kind` from `from` on, about `max_bytes` of them.
    pub fn read_log(
        &self,
        handle: &Handle,
        kind: LogKind,
        from: LogFrom,
        max_bytes: u32,
    ) -> Result<LogRead, ClientError> {
        let request = pb::ReadLogRequest {
            handle: handle.0.clone(),
            kind: pb::LogKind::from(kind).into(),
            from: Some(from.into()),
            max_bytes,
        };
        let read = self.call(request, |mut rpc, request| async move {
            rpc.read_log(request).await
        })?;
        Ok(read.into())
    }

    /// The PNG of `handle`'s screenshot at `path`, as its screenshots log names it.
    pub fn read_screenshot(&self, handle: &Handle, path: &str) -> Result<Vec<u8>, ClientError> {
        let request = pb::ReadScreenshotRequest {
            handle: handle.0.clone(),
            path: path.to_owned(),
        };
        let read = self.call(request, |mut rpc, request| async move {
            rpc.read_screenshot(request).await
        })?;
        Ok(read.png.to_vec())
    }

    /// What the daemon is and how it fares, with its log's newest `log_bytes`.
    pub fn diagnostics(&self, log_bytes: u32) -> Result<Diagnostics, ClientError> {
        let request = pb::GetDiagnosticsRequest { log_bytes };
        let read = self.call(request, |mut rpc, request| async move {
            rpc.get_diagnostics(request).await
        })?;
        Ok(read.into())
    }

    /// Stops the daemon.
    pub fn shutdown(&self) -> Result<(), ClientError> {
        self.call(pb::ShutdownRequest {}, |mut rpc, request| async move {
            rpc.shutdown(request).await
        })?;
        Ok(())
    }
}
