//! App control as `koyo.app.v1` serves it: each connection, as it reached the app, served by
//! the eight services, which hand each call to the UI thread as its operation's own typed
//! [`Pending`] and answer what comes back, a refusal as a status with its `Failure`. Who calls
//! is the session the call names, which `OpenSession` opened on the same connection (`session`);
//! what's followed is sent on a stream of its own (`follow`).

mod follow;
mod services;
mod session;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use koyo_app_api::convert::refusal;
use koyo_app_api::rpc::{SESSION_HEADER, request_id, session_named};
use tonic::{Request, Response, Status};

use super::caller::Piped;
use super::exec::Run;
use super::pipeline::Pending;
use super::{Answer as Reply, Caller, Request as Asked};

pub(crate) use services::routes;

/// How a connection reached the app, which says who its sessions are.
#[derive(Clone, Debug)]
pub(crate) enum Reached {
    /// The app's socket, which only this machine's user reaches: a session is who it says.
    Socket,
    /// A window pipe the app dialed for a chat on another host: a session is that chat, as its
    /// host named it.
    Window(Piped),
    /// The app's forwarded socket, which only the gateway reaches, passing on the calls of one
    /// device of the pool on each connection: a session is the person on the device the gateway
    /// names in `koyo-caller`.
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

/// The sessions opened on a connection, by number: each its caller.
type Sessions = Arc<Mutex<HashMap<u64, Caller>>>;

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

    /// The caller of the session `request` names in its metadata, one opened on this
    /// connection.
    fn session<T>(&self, request: &Request<T>) -> Result<Caller, Status> {
        let named = session_named(request).and_then(|id| id.parse::<u64>().ok());
        let sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        let caller = named.and_then(|session| sessions.get(&session).cloned());
        caller.ok_or_else(|| {
            Status::unauthenticated(format!(
                "A call names the session AppService.OpenSession opened on its connection, in \
                 {SESSION_HEADER}."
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
