//! The stand-in's services: `koyo.app.v1`'s eight, from the registry, sized as the app's are,
//! made for the socket each connection came on. An operation's RPC is answered as the test
//! says; the session's and the follows' are the stand-in's own.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::{Stream, StreamExt as _};
use koyo_proto::app::v1 as pb;
use koyo_rpc::call::Invalid;
use koyo_rpc::{Caller, DoorChat, Origin};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tonic::service::Routes;
use tonic::{Request, Response, Status};

use super::{Answer, Call, Follow as Following, Heard, Shared};
use crate::accounts::{AccountPick, PICK_ACCOUNT};
use crate::convert::refusal;
use crate::ops::app::AppStatus;
use crate::ops::project::ProjectList;
use crate::ops::settings::SettingsGet;
use crate::ops::tab::TabList;
use crate::rpc::{Follow, FollowAccounts, FollowLook, MAX_ANSWER, MAX_CALL, Rpc, request_id, session_named};
use crate::{Introduction, Welcome};

/// A server stream's messages.
type Messages<M> = Pin<Box<dyn Stream<Item = Result<M, Status>> + Send>>;

/// What the stand-in serves on a connection: what its services share, and the socket the
/// connection came on.
#[derive(Clone)]
pub(super) struct Served {
    shared: Arc<Shared>,
    origin: Origin,
}

/// The services, each an operation's RPC answered by [`Served::call`], with what's their own.
macro_rules! stood_in {
    ([$({ $($own:tt)* })+] $($field:ident $server:ident::{$service:ident, $make:ident} {
        $($variant:ident => $op:ty, $method:ident($request:ident, $response:ident),)+
    })+) => {
        /// Every service of `koyo.app.v1`, served by the stand-in on a connection that came on
        /// the socket `origin` names.
        pub(super) fn routes(shared: &Arc<Shared>, origin: &Origin) -> Routes {
            let served = Served {
                shared: Arc::clone(shared),
                origin: origin.clone(),
            };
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
        type FollowAccountsStream = Messages<pb::FollowAccountsResponse>;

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

        async fn follow_accounts(
            &self,
            request: Request<pb::FollowAccountsRequest>,
        ) -> Result<Response<Self::FollowAccountsStream>, Status> {
            self.follow::<FollowAccounts>(request).await
        }

        async fn pick_account(
            &self,
            request: Request<pb::PickAccountRequest>,
        ) -> Result<Response<pb::PickAccountResponse>, Status> {
            self.asked(PICK_ACCOUNT, request, AccountPick::try_from)
                .await
                .map(|()| Response::new(pb::PickAccountResponse {}))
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
            request: Request<pb::FollowLookRequest>,
        ) -> Result<Response<Self::FollowLookStream>, Status> {
            self.follow::<FollowLook>(request).await
        }
    }
]);

impl Served {
    /// Who made `request`, a call that names a session the stand-in opened: the app refuses one
    /// that doesn't, and one passed on by the gateway that names no caller.
    fn session<T>(&self, request: &Request<T>) -> Result<Caller, Status> {
        let caller = Caller::of(&self.origin, request.metadata())?;
        let named = session_named(request);
        if named.is_some_and(|id| self.shared.sessions.lock().iter().any(|open| open == id)) {
            Ok(caller)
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
        Caller::of(&self.origin, request.metadata())?;
        let introduction = Introduction::try_from(request.into_inner())?;
        let _ = self.shared.told.send(Heard::Open(introduction));
        let session = (self.shared.next_session.fetch_add(1, Ordering::Relaxed)).to_string();
        self.shared.sessions.lock().push(session.clone());
        let welcome = Welcome {
            session,
            grant: self.shared.grant.clone(),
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
        let output = self.asked(Op::NAME, request, Op::input).await?;
        Ok(Response::new(Op::response(output)))
    }

    /// What the test answers `operation`, asked what `input` reads of `request`.
    async fn asked<R, I: Serialize, T: DeserializeOwned + Send + 'static>(
        &self,
        operation: &'static str,
        request: Request<R>,
        input: impl FnOnce(R) -> Result<I, Invalid>,
    ) -> Result<T, Status> {
        let caller = self.session(&request)?;
        let request_id = request_id(&request)?.map(|id| id.as_str().to_owned());
        let chat = DoorChat::named(request.metadata());
        let call = Call {
            operation,
            input: json(&input(request.into_inner())?)?,
            request_id,
            caller,
            chat,
        };
        let _ = self.shared.told.send(Heard::Call(call.clone()));
        let answer = Arc::clone(&self.shared.answer);
        tokio::task::spawn_blocking(move || read::<T>(&answer, &call))
            .await
            .map_err(|error| Status::internal(format!("the stand-in's answer: {error}")))?
    }

    /// A follow of `F`: its state now, read as a call of what it follows would be, then each the
    /// test has it send ([`super::StandIn::push`]), none missed between the two.
    async fn follow<F: Follow>(
        &self,
        request: Request<F::FollowRequest>,
    ) -> Result<Response<Messages<F::FollowResponse>>, Status> {
        let caller = self.session(&request)?;
        let chat = DoorChat::named(request.metadata());
        let input = json(&F::follow_input(request.into_inner())?)?;
        let (sender, states) = unbounded();
        let mut next = state::<F>(sender, input, (caller, chat));
        let shared = Arc::clone(&self.shared);
        tokio::task::spawn_blocking(move || {
            let mut follows = shared.follows.lock();
            if next(&shared.answer) {
                follows.push(Following {
                    operation: F::FOLLOWS,
                    next: Box::new(next),
                });
            }
        }).await.map_err(|error| Status::internal(format!("the stand-in's state: {error}")))?;
        let _ = self.shared.told.send(Heard::Follow(F::FOLLOWS));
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

/// What reads a follow's next state, the answer of what `F` follows asked `input` by `caller`,
/// for the chat it names, and sends it on `sender`, answering whether the follow still takes
/// them.
fn state<F: Follow>(
    sender: UnboundedSender<Result<F::FollowResponse, Status>>,
    input: Value,
    (caller, chat): (Caller, Option<DoorChat>),
) -> impl FnMut(&Answer) -> bool + Send + 'static {
    move |answer| {
        let call = Call {
            operation: F::FOLLOWS,
            input: input.clone(),
            request_id: None,
            caller: caller.clone(),
            chat: chat.clone(),
        };
        let state = read::<F::State>(answer, &call).map(F::follow_response);
        sender.unbounded_send(state).is_ok()
    }
}
