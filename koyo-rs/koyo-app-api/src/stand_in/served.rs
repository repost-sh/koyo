//! The stand-in's services: `koyo.app.v1`'s eight, from the registry, sized as the app's are.
//! An operation's RPC is answered as the test says; the session's and the follows' are the
//! stand-in's own, and it follows no look.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::{Stream, StreamExt as _};
use koyo_proto::app::v1 as pb;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tonic::service::Routes;
use tonic::{Request, Response, Status};

use super::{Answer, Call, Follow as Following, Heard, Shared};
use crate::convert::refusal;
use crate::ops::app::AppStatus;
use crate::ops::project::ProjectList;
use crate::ops::settings::SettingsGet;
use crate::ops::tab::TabList;
use crate::rpc::{Follow, MAX_ANSWER, MAX_CALL, Rpc, request_id, session_named};
use crate::{Introduction, Welcome};

/// A server stream's messages.
type Messages<M> = Pin<Box<dyn Stream<Item = Result<M, Status>> + Send>>;

/// What the stand-in serves on each connection.
#[derive(Clone)]
pub(super) struct Served(pub(super) Arc<Shared>);

/// The services, each an operation's RPC answered by [`Served::call`], with what's their own.
macro_rules! stood_in {
    ([$({ $($own:tt)* })+] $($field:ident $server:ident::{$service:ident, $make:ident} {
        $($variant:ident => $op:ty, $method:ident($request:ident, $response:ident),)+
    })+) => {
        /// Every service of `koyo.app.v1`, served by the stand-in.
        pub(super) fn routes(served: &Served) -> Routes {
            Routes::default()
                $(.add_service(
                    pb::$server::$make::new(served.clone())
                        .max_decoding_message_size(MAX_CALL)
                        .max_encoding_message_size(MAX_ANSWER),
                ))+
        }

        $(
            #[tonic::async_trait]
            impl pb::$server::$service for Served {
                $($own)*

                $(
                    async fn $method(
                        &self,
                        request: Request<pb::$request>,
                    ) -> Result<Response<pb::$response>, Status> {
                        self.call::<$op>(request).await
                    }
                )+
            }
        )+
    };
}

crate::with_operations!(stood_in, [
    {
        type OpenSessionStream = Messages<pb::OpenSessionResponse>;
        type FollowAppStatusStream = Messages<pb::FollowAppStatusResponse>;

        async fn open_session(
            &self,
            request: Request<pb::OpenSessionRequest>,
        ) -> Result<Response<Self::OpenSessionStream>, Status> {
            self.open(request)
        }

        async fn follow_app_status(
            &self,
            request: Request<pb::FollowAppStatusRequest>,
        ) -> Result<Response<Self::FollowAppStatusStream>, Status> {
            self.follow::<AppStatus>(request).await
        }
    }
    {
        type FollowProjectsStream = Messages<pb::FollowProjectsResponse>;

        async fn follow_projects(
            &self,
            request: Request<pb::FollowProjectsRequest>,
        ) -> Result<Response<Self::FollowProjectsStream>, Status> {
            self.follow::<ProjectList>(request).await
        }
    }
    {
        type FollowTabsStream = Messages<pb::FollowTabsResponse>;

        async fn follow_tabs(
            &self,
            request: Request<pb::FollowTabsRequest>,
        ) -> Result<Response<Self::FollowTabsStream>, Status> {
            self.follow::<TabList>(request).await
        }
    }
    {}
    {}
    {}
    {}
    {
        type FollowSettingsStream = Messages<pb::FollowSettingsResponse>;
        type FollowLookStream = Messages<pb::FollowLookResponse>;

        async fn follow_settings(
            &self,
            request: Request<pb::FollowSettingsRequest>,
        ) -> Result<Response<Self::FollowSettingsStream>, Status> {
            self.follow::<SettingsGet>(request).await
        }

        async fn follow_look(
            &self,
            _: Request<pb::FollowLookRequest>,
        ) -> Result<Response<Self::FollowLookStream>, Status> {
            Err(Status::unimplemented("the stand-in follows no look"))
        }
    }
]);

impl Served {
    /// Whether `request` names a session the stand-in opened: the app refuses one that doesn't.
    fn session<T>(&self, request: &Request<T>) -> Result<(), Status> {
        let named = session_named(request);
        if named.is_some_and(|id| self.0.sessions.lock().iter().any(|open| open == id)) {
            Ok(())
        } else {
            Err(Status::unauthenticated(
                "no session of the stand-in's is named",
            ))
        }
    }

    /// `OpenSession`: the welcome, then nothing until the client lets go or the stand-in stops.
    fn open(
        &self,
        request: Request<pb::OpenSessionRequest>,
    ) -> Result<Response<Messages<pb::OpenSessionResponse>>, Status> {
        let introduction = Introduction::try_from(request.into_inner())?;
        let _ = self.0.told.send(Heard::Open(introduction));
        let session = (self.0.next_session.fetch_add(1, Ordering::Relaxed)).to_string();
        self.0.sessions.lock().push(session.clone());
        let welcome = Welcome {
            session,
            grant: self.0.grant.clone(),
        };
        let first = pb::OpenSessionResponse {
            kind: Some(pb::open_session_response::Kind::Welcome(welcome.into())),
        };
        let stream: Messages<_> =
            Box::pin(futures::stream::iter([Ok(first)]).chain(futures::stream::pending()));
        Ok(Response::new(stream))
    }

    /// A call of `Op`, answered as the test says.
    async fn call<Op: Rpc>(&self, request: Request<Op::Request>) -> Result<Response<Op::Response>, Status> {
        self.session(&request)?;
        let request_id = request_id(&request)?.map(|id| id.as_str().to_owned());
        let call = Call {
            operation: Op::NAME,
            input: json(&Op::input(request.into_inner())?)?,
            request_id,
        };
        let _ = self.0.told.send(Heard::Call(call.clone()));
        let answer = Arc::clone(&self.0.answer);
        let output = tokio::task::spawn_blocking(move || read::<Op::Output>(&answer, &call))
            .await
            .map_err(|error| Status::internal(format!("the stand-in's answer: {error}")))??;
        Ok(Response::new(Op::response(output)))
    }

    /// A follow of `Op`: its state now, read as a call of it would be, then each the test has
    /// it send ([`super::StandIn::push`]).
    async fn follow<Op: Follow>(
        &self,
        request: Request<Op::FollowRequest>,
    ) -> Result<Response<Messages<Op::FollowResponse>>, Status> {
        self.session(&request)?;
        let input = json(&Op::follow_input(request.into_inner())?)?;
        let (sender, states) = unbounded();
        let mut next = state::<Op>(sender, input);
        let answer = Arc::clone(&self.0.answer);
        let next = tokio::task::spawn_blocking(move || next(&answer).then_some(next))
            .await
            .map_err(|error| Status::internal(format!("the stand-in's state: {error}")))?;
        if let Some(next) = next {
            self.0.follows.lock().push(Following {
                operation: Op::NAME,
                next: Box::new(next),
            });
        }
        let _ = self.0.told.send(Heard::Follow(Op::NAME));
        let states: Messages<_> = Box::pin(states);
        Ok(Response::new(states))
    }
}

/// `value` as JSON.
fn json(value: &impl Serialize) -> Result<Value, Status> {
    serde_json::to_value(value).map_err(|error| Status::internal(error.to_string()))
}

/// What `answer` makes of `call`, read as a `T`.
fn read<T: DeserializeOwned>(answer: &Answer, call: &Call) -> Result<T, Status> {
    let answered = answer(call).map_err(|error| refusal(&error))?;
    serde_json::from_value(answered).map_err(|error| {
        Status::internal(format!(
            "the stand-in's answer to {}: {error}",
            call.operation
        ))
    })
}

/// What reads a follow's next state, the answer of `Op` asked `input`, and sends it on
/// `sender`, answering whether the follow still takes them.
fn state<Op: Follow>(
    sender: UnboundedSender<Result<Op::FollowResponse, Status>>,
    input: Value,
) -> impl FnMut(&Answer) -> bool + Send + 'static {
    move |answer| {
        let call = Call {
            operation: Op::NAME,
            input: input.clone(),
            request_id: None,
        };
        let state = read::<Op::Output>(answer, &call).map(Op::follow_response);
        sender.unbounded_send(state).is_ok()
    }
}
