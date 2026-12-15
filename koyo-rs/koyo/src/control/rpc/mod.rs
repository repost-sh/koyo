//! App control as `koyo.app.v1` serves it: each connection, as it reached the app, served by
//! the eight services, which hand each call to the UI thread as its operation's own typed
//! [`Pending`] and answer what comes back, a refusal as a status with its `Failure`. Who calls
//! is the session the call names, which `OpenSession` opened on the same connection, the call
//! coming as the session came (`session`); what's followed is sent on a stream of its own
//! (`follow`).

mod follow;
mod services;
mod session;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use koyo_app_api::convert::refusal;
use koyo_app_api::rpc::{SESSION_HEADER, request_id, session_named};
use koyo_rpc::{CHAT_HEADER, DoorChat};
use tonic::metadata::MetadataMap;
use tonic::{Request, Response, Status};

use super::caller::Came;
use super::exec::Run;
use super::pipeline::Pending;
use super::{Answer as Reply, Caller, Request as Asked};

pub(crate) use services::routes;

/// How a connection reached the app, which says who its sessions are.
#[derive(Clone, Debug)]
pub(crate) enum Reached {
    /// The app's socket, which only this machine's user reaches: a session is who it says.
    Socket,
    /// The app's forwarded socket, which only the gateway reaches, passing on the calls of one
    /// device of the pool on each connection: a session is the person on the device the gateway
    /// names in `koyo-caller`, or, when the call names a chat in `koyo-chat`, that Cloud chat on
    /// the server the device is, whose container's door passed the call on.
    Gateway,
}

/// One connection's services: how it reached the app, the channel to the UI thread, and the
/// sessions opened on it, by number.
#[derive(Clone)]
pub(crate) struct Served {
    reached: Reached,
    requests: UnboundedSender<Asked>,
    sessions: Sessions,
}

/// The sessions opened on a connection, by number: how each came, and its caller.
type Sessions = Arc<Mutex<HashMap<u64, (Came, Caller)>>>;

type Answer<T> = Result<Response<T>, Status>;

impl Served {
    /// The services of a connection that reached the app as `reached`, handing what they're
    /// asked to `requests`.
    fn new(reached: &Reached, requests: &UnboundedSender<Asked>) -> Served {
        Served {
            reached: reached.clone(),
            requests: requests.clone(),
            sessions: Arc::default(),
        }
    }

    /// Hands the UI thread what `asking` makes of the reply it's to give, and waits for its
    /// answer: a refusal as a status with its `Failure`.
    async fn ask_for<T: Send + 'static>(
        &self,
        asking: impl FnOnce(Reply<T>) -> Asked,
    ) -> Result<T, Status> {
        let (reply, answered) = oneshot::channel();
        let asked = asking(Box::new(move |result| {
            let _ = reply.send(result);
        }));
        (self.requests.unbounded_send(asked))
            .map_err(|_quitting| Status::unavailable("Koyo is quitting."))?;
        let answered = answered.await.map_err(|_unanswered| {
            Status::unavailable("Koyo is quitting, so the call went unanswered.")
        })?;
        answered.map_err(|error| refusal(&error))
    }

    /// How a call with `metadata` came: on the app's socket, as who it says; on the forwarded
    /// socket, as the person on the device the gateway names, or as the Cloud chat the call names
    /// on that device, the server whose door passed it on. A call the gateway passes on from no
    /// device is refused.
    fn came(&self, metadata: &MetadataMap) -> Result<Came, Status> {
        if matches!(self.reached, Reached::Socket) {
            return Ok(Came::Here);
        }
        let device = match koyo_rpc::Caller::forwarded(metadata)? {
            koyo_rpc::Caller::Device(key) => key,
            koyo_rpc::Caller::Here | koyo_rpc::Caller::Container(_) => {
                return Err(Status::permission_denied(
                    "Koyo takes the calls the gateway passes on from the pool's devices alone.",
                ));
            }
        };
        let Some(named) = metadata.get(CHAT_HEADER) else {
            return Ok(Came::Device(device));
        };
        let chat = (named.to_str().ok())
            .and_then(|named| named.parse::<DoorChat>().ok())
            .ok_or_else(|| Status::invalid_argument(format!("{CHAT_HEADER} names no chat.")))?;
        Ok(Came::Chat {
            host: device,
            chat,
        })
    }

    /// The caller of the session `request` names in its metadata, one opened on this
    /// connection, which the call comes as the session came.
    fn session<T>(&self, request: &Request<T>) -> Result<Caller, Status> {
        let came = self.came(request.metadata())?;
        let named = session_named(request).and_then(|id| id.parse::<u64>().ok());
        let sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        let caller = named
            .and_then(|session| sessions.get(&session))
            .filter(|(opened, _)| *opened == came)
            .map(|(_, caller)| caller.clone());
        caller.ok_or_else(|| {
            Status::unauthenticated(format!(
                "A call names the session AppService.OpenSession opened on its connection, in \
                 {SESSION_HEADER}, as it opened it."
            ))
        })
    }

    /// Carries out a call of `Op`: its caller, request id and input read off `request`, handed
    /// to the UI thread, and its answer as `Op`'s response.
    async fn call<Op: Run>(&self, request: Request<Op::Request>) -> Answer<Op::Response> {
        let caller = self.session(&request)?;
        let request_id = request_id(&request)?;
        let input = Op::input(request.into_inner())?;
        let output = self
            .ask_for(|reply| {
                Asked::Call(Box::new(Pending::<Op> {
                    caller,
                    request_id,
                    input,
                    reply,
                }))
            })
            .await?;
        Ok(Response::new(Op::response(output)))
    }
}
