//! What the app asks of the phone, and what it answers: plain data both ways, so a request
//! crosses a C boundary as JSON and its answer, or a [`PhoneError`], comes back as JSON.

use std::path::PathBuf;
use std::sync::Arc;

use koyo_agent_wire::protocol::ids::ThreadId;
use koyo_agent_wire::protocol::methods::{
    CreateParams, RequestsRespond, RespondParams, ThreadsCreate,
};
use koyo_agent_wire::protocol::model::{Thread, ThreadSummary};
use koyo_gateway_wire::{DeviceId, JoinCode};
use koyo_term_wire::{Handle, TerminalRecord, TerminalSummary};
use koyo_workspace_wire::{Listing, Project};
use serde::{Deserialize, Serialize};

use crate::chats::{self, FileToSend};
use crate::error::PhoneError;
use crate::lists;
use crate::shared::Shared;
use crate::terminals::{self, Act};
use crate::update::ThreadView;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Joins the pool of the host that showed `code`, as scanned or written, from inside
    /// another pool too.
    Join { code: String },
    /// Removes `device` from the pool for good. This phone leaves, and is answered done
    /// whether or not a host could be told.
    Remove { device: DeviceId },
    /// `host`'s projects, as they are now, and each time one is added or removed there,
    /// `Update::Projects`.
    Projects { host: DeviceId },
    /// `project`'s worktrees on `host`, and each time they change, `Update::Worktrees`.
    Follow { host: DeviceId, project: PathBuf },
    /// `host`'s threads, as they are now, and each time they change, `Update::Threads`.
    Threads { host: DeviceId },
    /// A new thread on `host`, working in `cwd`.
    CreateThread { host: DeviceId, cwd: String },
    /// `thread` on `host` as it is now, and each time it changes, `Update::Thread`.
    OpenThread { host: DeviceId, thread: ThreadId },
    /// Stops following `thread` on `host` here: it changes no more on this phone, and stays as
    /// it is everywhere.
    LeaveThread { host: DeviceId, thread: ThreadId },
    /// Closes `thread` on `host` on every device, as closing its tab does: a chat no tab shows
    /// any more is stopped (D13).
    CloseThread { host: DeviceId, thread: ThreadId },
    /// Sends `text` to `thread` on `host`, with `files`.
    Send {
        host: DeviceId,
        thread: ThreadId,
        text: String,
        files: Vec<FileToSend>,
    },
    /// Stops `thread`'s turn on `host`.
    Stop { host: DeviceId, thread: ThreadId },
    /// Answers what an agent on `host` asks.
    Respond {
        host: DeviceId,
        respond: RespondParams,
    },
    /// `host`'s terminals, in `worktree` or in all of them, and each time one opens, closes or
    /// is renamed there, all of them, `Update::Terminals`.
    Terminals {
        host: DeviceId,
        #[serde(skip_serializing_if = "Option::is_none")]
        worktree: Option<PathBuf>,
    },
    /// A new terminal in `worktree` on `host`, running the host's shell.
    OpenTerminal { host: DeviceId, worktree: PathBuf },
    /// Does `act` to `terminal` on `host`.
    Terminal {
        host: DeviceId,
        terminal: Handle,
        act: Act,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Done,
    Projects(Vec<Project>),
    Listing(Listing),
    Threads(Vec<ThreadSummary>),
    Thread(Box<Thread>),
    Opened(Box<ThreadView>),
    Terminals(Vec<TerminalSummary>),
    Terminal(Box<TerminalRecord>),
}

/// Does what `request` asks, blocking until it's done.
pub fn handle(
    phone: &crate::Phone,
    shared: &Arc<Shared>,
    request: Request,
) -> Result<Answer, PhoneError> {
    match request {
        Request::Join { code } => {
            let code: JoinCode = code.parse().map_err(PhoneError::Code)?;
            phone.join(&code).map(|()| Answer::Done)
        }
        Request::Remove { device } => phone.remove(device).map(|()| Answer::Done),
        Request::Projects { host } => lists::projects(shared, host).map(Answer::Projects),
        Request::Follow { host, project } => {
            let services = shared.services(host)?;
            let listing = shared.answer(host, services.workspace.follow(&project))?;
            lists::followed(shared, host, project);
            Ok(Answer::Listing(listing))
        }
        Request::Threads { host } => lists::threads(shared, host).map(Answer::Threads),
        Request::CreateThread { host, cwd } => {
            let services = shared.services(host)?;
            let params = CreateParams {
                cwd,
                provider: None,
                model: None,
                effort: None,
                fast: false,
                permission: None,
                plan: false,
            };
            let thread = shared.answer(host, services.chats.request::<ThreadsCreate>(&params))?;
            Ok(Answer::Thread(Box::new(thread)))
        }
        Request::OpenThread { host, thread } => {
            chats::open(shared, host, thread).map(|view| Answer::Opened(Box::new(view)))
        }
        Request::LeaveThread { host, thread } => {
            chats::leave(shared, host, thread).map(|()| Answer::Done)
        }
        Request::CloseThread { host, thread } => {
            chats::close(shared, host, thread).map(|()| Answer::Done)
        }
        Request::Send {
            host,
            thread,
            text,
            files,
        } => chats::send(shared, host, thread, text, &files).map(|()| Answer::Done),
        Request::Stop { host, thread } => chats::stop(shared, host, thread).map(|()| Answer::Done),
        Request::Respond { host, respond } => {
            let services = shared.services(host)?;
            let answered = services.chats.request::<RequestsRespond>(&respond);
            shared.answer(host, answered).map(|_| Answer::Done)
        }
        Request::Terminals { host, worktree } => {
            let listed = terminals::list(shared, host, worktree)?;
            lists::follow_terminals(shared, host);
            Ok(Answer::Terminals(listed))
        }
        Request::OpenTerminal { host, worktree } => terminals::open(shared, host, worktree)
            .map(|terminal| Answer::Terminal(Box::new(terminal))),
        Request::Terminal {
            host,
            terminal,
            act,
        } => terminals::act(shared, host, &terminal, act).map(|()| Answer::Done),
    }
}
