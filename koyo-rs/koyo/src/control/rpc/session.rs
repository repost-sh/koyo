//! A session: opened by `OpenSession`, which the UI thread answers as it answers who calls
//! (`auth`): a welcome with the caller's grant and its session's number, after asking the person
//! when the client is one they haven't allowed, or why not. On the forwarded socket the caller is
//! the device the gateway names, and a call that names none, or names a container, is refused
//! here. The session then lasts as long as
//! its stream: as the client lets go of it, or its connection ends, the session is forgotten
//! here, and its welcome's ending tells the UI thread, which ends its follows and the consents
//! given it.

use std::pin::Pin;
use std::sync::{Arc, PoisonError};
use std::task::{Context, Poll};

use futures::Stream;
use koyo_app_api::Introduction;
use koyo_proto::app::v1 as pb;
use tonic::{Request, Response, Status};

use super::super::caller::Came;
use super::super::{Ending, Hello, Request as Asked, Welcome};
use super::{Answer, Reached, Served, Sessions};

/// A session's stream: its welcome, then nothing until it ends.
pub(crate) struct Session {
    welcome: Option<pb::OpenSessionResponse>,
    _end: End,
}

impl Stream for Session {
    type Item = Result<pb::OpenSessionResponse, Status>;

    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.get_mut().welcome.take() {
            Some(welcome) => Poll::Ready(Some(Ok(welcome))),
            None => Poll::Pending,
        }
    }
}

/// What ends a session as its stream is let go: it's forgotten here, then its ending tells the
/// UI thread.
struct End {
    session: u64,
    sessions: Sessions,
    _ending: Ending,
}

impl Drop for End {
    fn drop(&mut self) {
        (self.sessions.lock().unwrap_or_else(PoisonError::into_inner)).remove(&self.session);
    }
}

impl Served {
    /// Opens a session for who `request` says calls, as the UI thread welcomes it.
    pub(super) async fn open(&self, request: Request<pb::OpenSessionRequest>) -> Answer<Session> {
        let came = match &self.reached {
            Reached::Socket => Came::Here,
            Reached::Window(piped) => Came::Piped(piped.clone()),
            Reached::Gateway => match koyo_rpc::Caller::forwarded(request.metadata())? {
                koyo_rpc::Caller::Device(key) => Came::Device(key),
                koyo_rpc::Caller::Here | koyo_rpc::Caller::Container(_) => {
                    return Err(Status::permission_denied(
                        "Koyo takes the calls the gateway passes on from the pool's devices alone; a Cloud chat's agent calls through its window pipe.",
                    ));
                }
            },
        };
        let introduction = Introduction::try_from(request.into_inner())?;
        let Welcome {
            caller,
            grant,
            ending,
        } = self
            .ask_for(|reply| {
                Asked::Open(Box::new(Hello {
                    introduction,
                    came,
                    reply,
                }))
            })
            .await?;
        let session = caller.session;
        (self.sessions.lock().unwrap_or_else(PoisonError::into_inner)).insert(session, caller);
        let welcome = pb::Welcome::from(koyo_app_api::Welcome {
            session: session.to_string(),
            grant,
        });
        Ok(Response::new(Session {
            welcome: Some(pb::OpenSessionResponse {
                kind: Some(pb::open_session_response::Kind::Welcome(welcome)),
            }),
            _end: End {
                session,
                sessions: Arc::clone(&self.sessions),
                _ending: ending,
            },
        }))
    }
}
