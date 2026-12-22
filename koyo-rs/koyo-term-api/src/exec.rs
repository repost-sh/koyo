//! Carrying out the catalog's operations over a connection to
//! the daemon, as the caller that connection is: what it was granted, and the answer a repeated
//! request id gets back. Writing to a terminal takes control of one no one holds, and the hold
//! lapses on its own, so an agent never asks for it.

mod log;
mod read;
mod resize;
mod shape;

use std::collections::VecDeque;
use std::sync::Arc;

use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::catalog::args::{CloseArgs, CommandArg, ListArgs, OpenArgs};
use crate::catalog::{Scope, operation};
use crate::{
    Account, Actor, ActorKind, ClientError, CloseAfterExit, Connection, ErrorCode, Handle,
    OpenRequest, Place, Program, ProtocolError, Selector, Size, Status, TerminalRecord,
    TerminalSummary,
};

/// An operation's answer: what it found, and a line saying so.
#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub structured: Value,
    pub summary: String,
}

/// How many answers are kept for repeated request ids.
const RECEIPTS: usize = 256;

pub struct Executor {
    connection: Arc<Connection>,
    /// Who the daemon takes the connection to be.
    actor: Actor,
    grants: Vec<Scope>,
    /// Answers by request id, with the arguments that got them.
    receipts: Mutex<VecDeque<(String, Value, Done)>>,
}

impl Executor {
    pub fn new(connection: Arc<Connection>, actor: Actor, grants: &[Scope]) -> Self {
        Executor {
            connection,
            actor,
            grants: grants.to_vec(),
            receipts: Mutex::default(),
        }
    }

    /// Whether the daemon connection ended, so a new one is needed.
    pub fn is_closed(&self) -> bool {
        self.connection.is_closed()
    }

    /// Ends the daemon connection, though others still hold it: the daemon ends this
    /// client's pins and leases, and whoever reads it learns it's closed.
    pub fn disconnect(&self) {
        self.connection.close();
    }

    /// Carries out operation `name` with `args`, as the MCP's `tools/call` asks.
    pub fn call(&self, name: &str, args: Value) -> Result<Done, ProtocolError> {
        let operation = operation(name)
            .ok_or_else(|| invalid(format!("there is no operation called {name}")))?;
        if !self.grants.contains(&operation.scope) {
            return Err(ProtocolError::new(
                ErrorCode::ScopeDenied,
                format!(
                    "{name} needs {}, which this client wasn't granted",
                    operation.scope.name()
                ),
            ));
        }
        let args = if args.is_null() { json!({}) } else { args };
        let request_id = args
            .get("requestId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(id) = &request_id
            && let Some(done) = self.receipt(id, &args)?
        {
            return Ok(done);
        }
        let done = match name {
            "terminal_list" => self.list(&parse(&args)?),
            "terminal_open" => self.open(parse(&args)?),
            "terminal_send" => self.send(parse(&args)?),
            "terminal_read" => self.read(&parse(&args)?),
            "terminal_wait" => self.wait(&parse(&args)?),
            "terminal_log" => self.log(&parse(&args)?),
            "terminal_resize" => self.resize(&parse(&args)?),
            "terminal_close" => self.close(&parse(&args)?),
            _ => Err(invalid(format!("{name} isn't carried out here yet"))),
        }?;
        if let Some(id) = request_id {
            let mut receipts = self.receipts.lock();
            if receipts.len() == RECEIPTS {
                receipts.pop_front();
            }
            receipts.push_back((id, args, done.clone()));
        }
        Ok(done)
    }

    /// The answer `id` got before, if the same arguments came with it.
    fn receipt(&self, id: &str, args: &Value) -> Result<Option<Done>, ProtocolError> {
        let valid = (1..=128).contains(&id.len())
            && (id.bytes()).all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !valid {
            return Err(invalid(
                "requestId is 1 to 128 letters, digits, `_` and `-`",
            ));
        }
        match self.receipts.lock().iter().find(|(seen, ..)| seen == id) {
            Some((_, given, done)) if given == args => Ok(Some(done.clone())),
            Some(_) => Err(ProtocolError::new(
                ErrorCode::RequestConflict,
                "that requestId came with other arguments before",
            )),
            None => Ok(None),
        }
    }

    /// What a call of the session answered, its failure in the terminal tools' words.
    fn answer<T>(called: Result<T, ClientError>) -> Result<T, ProtocolError> {
        called.map_err(|error| match error {
            ClientError::Protocol(error) => error,
            ClientError::Timeout => ProtocolError::new(
                ErrorCode::Timeout,
                "the terminal daemon didn't answer in time",
            )
            .retryable(),
            other => ProtocolError::new(
                ErrorCode::Internal,
                format!("the terminal daemon couldn't be reached: {other}"),
            )
            .retryable(),
        })
    }

    /// The terminal `handle` now, open or closed a moment ago.
    fn record(&self, handle: &Handle) -> Result<TerminalRecord, ProtocolError> {
        Ok(Self::answer(self.connection.get_terminal(handle))?.summary.record)
    }

    fn list(&self, args: &ListArgs) -> Result<Done, ProtocolError> {
        let worktree = (args.worktree.as_deref()).map_or(Selector::Current, Selector::parse);
        let mut terminals = Self::answer(self.connection.list_terminals(Some(&worktree)))?;
        terminals.sort_by_key(|t| t.record.created_ms);
        let named: Vec<String> = (terminals.iter())
            .map(|t| format!("{} ({})", t.record.display_title(), t.record.status.words()))
            .collect();
        let summary = match named.len() {
            0 => "no terminals".to_owned(),
            1 => format!("1 terminal: {}", named.join(", ")),
            n => format!("{n} terminals: {}", named.join(", ")),
        };
        let listed: Vec<Value> = (terminals.iter())
            .map(|TerminalSummary { record, preview }| shape::record(record, preview))
            .collect();
        Ok(Done {
            structured: json!({ "terminals": listed }),
            summary,
        })
    }

    fn open(&self, args: OpenArgs) -> Result<Done, ProtocolError> {
        let program = args.command.map(|command| match command {
            CommandArg::Line(line) => Program::Line(line),
            CommandArg::Argv(given) => Program::argv(given),
        });
        let request = OpenRequest {
            place: Place::Worktree {
                selector: (args.worktree.as_deref()).map_or(Selector::Current, Selector::parse),
                cwd: args.cwd,
            },
            program,
            env: args.env.unwrap_or_default(),
            account: Account::InUse,
            size: args.size.map(|size| Size::cells(size.cols, size.rows)),
            close_after_exit: CloseAfterExit::Never,
        };
        let mut record = Self::answer(self.connection.open(&request))?;
        if let Ok(control) = self.connection.claim(&record.handle) {
            record.control = control;
        }
        let pinned = args.size.map(|size| self.pin_opened(&mut record, size));
        let mut summary = format!("opened {} ({})", record.display_title(), record.handle);
        let mut structured = json!({ "terminal": shape::record(&record, "") });
        if let Some(pinned) = pinned {
            summary.push_str(&resize::opened(&mut structured, &record, pinned));
        }
        Ok(Done {
            structured,
            summary,
        })
    }

    /// Closes a terminal, ending its program: any an agent opened, and any other once its
    /// program ended, or as it runs when the client was granted destruction.
    fn close(&self, args: &CloseArgs) -> Result<Done, ProtocolError> {
        let record = self.record(&args.terminal)?;
        let live = record.status != Status::Exited && record.pid.is_some();
        let agents = record.created_by.kind == ActorKind::Agent;
        if live && !agents && !self.grants.contains(&Scope::Destructive) {
            return Err(ProtocolError::new(
                ErrorCode::ScopeDenied,
                format!(
                    "{}'s program runs and no agent opened it, so it's the person's to close",
                    record.display_title()
                ),
            ));
        }
        self.claiming(&record.handle, || self.connection.close_terminal(&record.handle))?;
        Ok(Done {
            summary: format!("closed {}", record.display_title()),
            structured: json!({ "closed": record.handle }),
        })
    }
}

fn parse<T: DeserializeOwned>(args: &Value) -> Result<T, ProtocolError> {
    serde_json::from_value(args.clone()).map_err(|error| invalid(error.to_string()))
}

fn invalid(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::InvalidArgument, message)
}
