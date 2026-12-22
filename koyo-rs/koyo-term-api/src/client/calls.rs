//! The session's calls, one a method, each waiting for its answer.

use koyo_proto::term::v1 as pb;

use super::{ClientError, Connection, REQUEST_TIMEOUT};
use crate::log::{LogKind, LogRead};
use crate::protocol::{
    FoundTerminal, LogFrom, OpenRequest, Program, ScreenRead, SendRequest, StreamRead, WaitRequest,
    Waited,
};
use crate::terminal::{
    CloseAfterExit, Control, Pinned, Selector, Size, TerminalRecord, TerminalSummary,
};
use crate::theme::Theme;
use crate::ulid::Handle;
use koyo_rpc::call::required;

impl Connection {
    /// The terminals of `worktree`, or every one when it's `None`.
    pub fn list_terminals(
        &self,
        worktree: Option<&Selector>,
    ) -> Result<Vec<TerminalSummary>, ClientError> {
        let request = pb::ListTerminalsRequest {
            worktree: worktree.map(Into::into),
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

    /// The terminal `handle`: open, or closed a moment ago and still read.
    pub fn get_terminal(&self, handle: &Handle) -> Result<FoundTerminal, ClientError> {
        let request = pb::GetTerminalRequest {
            handle: handle.0.clone(),
        };
        let found = self.call(request, |mut rpc, request| async move {
            rpc.get_terminal(request).await
        })?;
        Ok(found.try_into()?)
    }

    /// Makes the terminal `open` asks for, or finds the chat's or the process's it asks for.
    pub fn open(&self, open: &OpenRequest) -> Result<TerminalRecord, ClientError> {
        let request = pb::OpenRequest::from(open);
        let opened = self.call(request, |mut rpc, request| async move {
            rpc.open(request).await
        })?;
        Ok(required(opened.terminal, "terminal")?.try_into()?)
    }

    /// Runs `handle` again, `program` from now on when one is given, else what it ran, once its
    /// program ended, closed `close_after_exit` once it ends again: it after, as it is while its
    /// program runs.
    pub fn respawn(
        &self,
        handle: &Handle,
        program: Option<&Program>,
        close_after_exit: CloseAfterExit,
    ) -> Result<TerminalRecord, ClientError> {
        let request = pb::RespawnRequest {
            handle: handle.0.clone(),
            program: program.map(Into::into),
            close_after_exit: close_after_exit.into(),
        };
        let run = self.call(request, |mut rpc, request| async move {
            rpc.respawn(request).await
        })?;
        Ok(required(run.terminal, "terminal")?.try_into()?)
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

    /// Waits until `wait`'s terminal is as it asks, or its time runs out: how the wait ended.
    pub fn wait(&self, wait: &WaitRequest) -> Result<Waited, ClientError> {
        let request = pb::WaitRequest::from(wait);
        let answered = wait.timeout.saturating_add(REQUEST_TIMEOUT);
        let waited = self.call_within(request, answered, |mut rpc, request| async move {
            rpc.wait(request).await
        })?;
        Ok(waited.try_into()?)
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
    pub fn claim(&self, handle: &Handle) -> Result<Control, ClientError> {
        let request = pb::ClaimRequest {
            handle: handle.0.clone(),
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

    /// Stops the daemon.
    pub fn shutdown(&self) -> Result<(), ClientError> {
        self.call(pb::ShutdownRequest {}, |mut rpc, request| async move {
            rpc.shutdown(request).await
        })?;
        Ok(())
    }
}
