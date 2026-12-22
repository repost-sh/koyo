//! A blocking client of the app, over one pipe to it: its socket here, or a container's door, on
//! which every call names the Cloud chat it's made for. It opens its session as it connects and
//! keeps the session's stream
//! for as long as it lives; every call names the session, waits for its answer within its
//! deadline (the longer one when the person may have to confirm it), and answers the operation's
//! output or why not. It never connects again: a caller that keeps one makes another once its
//! connection ended ([`Client::is_closed`]). A call waits, so it's made where waiting is fine: a
//! thread of the caller's own, or a blocking task, never a task of a runtime.

use std::future::Future;
use std::time::Duration;

use koyo_proto::app::v1 as pb;
use koyo_proto::app::v1::app_service_client::AppServiceClient;
use koyo_rpc::call::{Invalid, deadline, within};
use koyo_rpc::channel::{Ended, Pipe};
use koyo_rpc::{CHAT_HEADER, DoorChat};
use serde::Serialize;
use serde_json::Value;
use tokio::task::AbortHandle;
use tonic::metadata::AsciiMetadataValue;
use tonic::transport::Channel;

use super::{CALL_TIMEOUT, Clients, REQUEST_ID_HEADER, Rpc, SessionName, WELCOME_TIMEOUT, runtime};
use crate::accounts::AccountPick;
use crate::convert::refused;
use crate::{
    CONFIRM_TIMEOUT, CallError, Command, ControlError, Info, Introduction, RequestId, Scope, Visit,
    Welcome,
};

/// One connection to the app, with its session. Calls may come from many threads at once.
#[derive(Debug)]
pub struct Client {
    pub(super) clients: Clients,
    grant: Vec<Scope>,
    ended: Ended,
    /// What keeps the session's stream, which ends the session as it's let go.
    holding: AbortHandle,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.holding.abort();
    }
}

/// An operation's answer, as a JSON client takes it: its output, and its one-line summary.
#[derive(Clone, Debug, PartialEq)]
pub struct Answered {
    pub output: Value,
    pub summary: String,
}

impl Client {
    /// A client of the app at the other end of `pipe`, its session opened as `introduction`
    /// says: the app may ask the person first, for up to two minutes.
    ///
    /// # Errors
    /// The app's refusal of the session (`control_disabled`, `user_declined`,
    /// `invalid_input`); `timeout` when it doesn't answer within [`WELCOME_TIMEOUT`]; the
    /// connection's end.
    pub fn open(pipe: impl Into<Pipe>, introduction: Introduction) -> Result<Client, CallError> {
        let runtime = runtime()?;
        let (channel, ended) = runtime
            .block_on(koyo_rpc::channel::on(pipe))
            .map_err(|_unopened| CallError::connection_lost())?;
        Client::open_naming(&channel, ended, introduction, None)
    }

    /// A client of the app through a container's door at the other end of `pipe`, for the Cloud
    /// chat `chat`, whose agent calls: every call, its session's opening first, names the chat
    /// ([`koyo_rpc::CHAT_HEADER`]), which the gateway asks the window that acts for it of, and that
    /// window's app admits the session as. Its session opened as `introduction` says, as
    /// [`open`](Client::open) opens one.
    ///
    /// # Errors
    /// As [`open`](Client::open)'s.
    pub fn open_as_chat(
        pipe: impl Into<Pipe>,
        introduction: Introduction,
        chat: &DoorChat,
    ) -> Result<Client, CallError> {
        let runtime = runtime()?;
        let named = AsciiMetadataValue::try_from(chat.header()).map_err(|error| {
            ControlError::internal(format!("The chat's id doesn't go in a header: {error}"))
        })?;
        let (channel, ended) = runtime
            .block_on(koyo_rpc::channel::on(pipe))
            .map_err(|_unopened| CallError::connection_lost())?;
        Client::open_naming(&channel, ended, introduction, Some(named))
    }

    /// A client of the app on `channel`, a connection whose end `ended` says, which other
    /// clients may share, as a phone's connection to a Mac's gateway carries every client of that
    /// Mac: its session opened as `introduction` says, as [`open`](Client::open) opens one.
    ///
    /// # Errors
    /// As [`open`](Client::open)'s.
    pub fn open_on(
        channel: &Channel,
        ended: Ended,
        introduction: Introduction,
    ) -> Result<Client, CallError> {
        Client::open_naming(channel, ended, introduction, None)
    }

    /// A client of the app on `channel`, whose every call names `chat`, when it's given.
    fn open_naming(
        channel: &Channel,
        ended: Ended,
        introduction: Introduction,
        chat: Option<AsciiMetadataValue>,
    ) -> Result<Client, CallError> {
        let runtime = runtime()?;
        let mut app = AppServiceClient::new(channel.clone());
        let mut asked = tonic::Request::new(pb::OpenSessionRequest::from(introduction));
        if let Some(chat) = &chat {
            asked.metadata_mut().insert(CHAT_HEADER, chat.clone());
        }
        let opening = async move {
            let mut stream = app.open_session(asked).await?.into_inner();
            let first = stream.message().await?;
            Ok((first, stream))
        };
        let (first, mut stream) = runtime
            .block_on(within(WELCOME_TIMEOUT, opening))
            .map_err(|_elapsed| ControlError::timeout("Koyo didn't welcome this client in time."))?
            .map_err(|status| refused(&status))?;
        let Some(pb::open_session_response::Kind::Welcome(welcome)) =
            first.and_then(|first| first.kind)
        else {
            return Err(CallError::connection_lost());
        };
        let Welcome { session, grant } = Welcome::try_from(welcome).map_err(|invalid| {
            ControlError::internal(format!("Koyo's welcome doesn't read: {invalid}"))
        })?;
        let session = AsciiMetadataValue::try_from(session.as_str()).map_err(|error| {
            ControlError::internal(format!("Koyo's session id doesn't read: {error}"))
        })?;
        let holding = runtime
            .spawn(async move { while let Ok(Some(_)) = stream.message().await {} })
            .abort_handle();
        Ok(Client {
            clients: Clients::on(channel, &SessionName { session, chat }),
            grant,
            ended,
            holding,
        })
    }

    /// What the app said the caller may do.
    pub fn grant(&self) -> &[Scope] {
        &self.grant
    }

    /// Whether its connection ended, or its session: every call fails from then on.
    pub fn is_closed(&self) -> bool {
        self.ended.is_ended() || self.holding.is_finished()
    }

    /// Comes once its connection ended.
    pub fn closed(&self) -> impl Future<Output = ()> + Send + 'static {
        self.ended.clone().wait()
    }

    /// Calls the operation `Op` with `input`, `request_id` making a repeat answer as the first
    /// did.
    ///
    /// # Errors
    /// The app's refusal; `timeout` when it doesn't answer in time; the connection's end.
    pub fn call<Op: Rpc>(
        &self,
        input: Op::Input,
        request_id: Option<&RequestId>,
    ) -> Result<Op::Output, CallError> {
        let request =
            Op::request(input).map_err(|Invalid(why)| ControlError::invalid_input(why))?;
        let mut request = deadline(request, timeout(&Info::of::<Op>()));
        if let Some(id) = request_id {
            (request.metadata_mut()).insert(REQUEST_ID_HEADER, id.header());
        }
        let answer = runtime()?
            .block_on(Op::send(self.clients.clone(), request))
            .map_err(|status| refused(&status))?;
        Op::output(answer.into_inner()).map_err(|invalid| {
            ControlError::internal(format!(
                "Koyo answered what this client can't read: {invalid}"
            ))
            .into()
        })
    }

    /// Makes the account `pick` names the one its provider's chats run as, as the person on a
    /// device of the pool.
    ///
    /// # Errors
    /// The app's refusal, of any caller but the person on a device among them; `timeout` when it
    /// doesn't answer in time; the connection's end.
    pub fn pick_account(&self, pick: AccountPick) -> Result<(), CallError> {
        let mut app = self.clients.app.clone();
        let request = deadline(pb::PickAccountRequest::from(pick), CALL_TIMEOUT);
        (runtime()?.block_on(app.pick_account(request)))
            .map(drop)
            .map_err(|status| refused(&status))
    }

    /// Calls `command`'s operation with its input, answered as JSON with its summary, as a
    /// client of MCP or the command line takes it.
    ///
    /// # Errors
    /// As [`Client::call`].
    pub fn command(
        &self,
        command: Command,
        request_id: Option<&RequestId>,
    ) -> Result<Answered, CallError> {
        command.visit(AsJson {
            client: self,
            request_id,
        })
    }
}

/// How long a call of the operation `info` describes may take: a call the person may have to
/// confirm, the prompt's two minutes more.
fn timeout(info: &Info) -> Duration {
    if info.may_confirm() {
        CALL_TIMEOUT + CONFIRM_TIMEOUT
    } else {
        CALL_TIMEOUT
    }
}

/// A call of any operation, answered as JSON.
struct AsJson<'a> {
    client: &'a Client,
    request_id: Option<&'a RequestId>,
}

impl Visit for AsJson<'_> {
    type Out = Result<Answered, CallError>;

    fn visit<Op: Rpc>(self, input: Op::Input) -> Self::Out {
        let output = self.client.call::<Op>(input, self.request_id)?;
        Ok(Answered {
            summary: Op::summary(&output),
            output: json(&output)?,
        })
    }
}

/// `value` as JSON.
fn json<T: Serialize>(value: &T) -> Result<Value, ControlError> {
    serde_json::to_value(value).map_err(|error| {
        ControlError::internal(format!(
            "Koyo's answer couldn't be written as JSON: {error}"
        ))
    })
}
