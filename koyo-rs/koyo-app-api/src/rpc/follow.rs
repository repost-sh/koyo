//! What a client follows: a read whose answer the app sends as the follow starts, then again
//! each time it differs from the last it sent (`app_status`, `project_list`, `tab_list` and
//! `settings_get`), how terminals look in the theme ([`FollowLook`]), or the accounts
//! the person picks among ([`FollowAccounts`]): each a [`Follow`]. A
//! [`Following`] keeps the latest state the app sent, and tells its caller each time another
//! came, until the caller lets go of it, or the app or the connection ends its stream, which it
//! says too.

use std::future::Future;

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, within};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tonic::{Request, Response, Status, Streaming};

use super::{CALL_TIMEOUT, Client, Clients, runtime};
use crate::accounts::PickableAccounts;
use crate::convert::refused;
use crate::ops::app::AppStatus;
use crate::ops::project::ProjectList;
use crate::ops::settings::SettingsGet;
use crate::ops::shared::NoInput;
use crate::ops::tab::TabList;
use crate::session::Look;
use crate::{CallError, ControlError, Operation};

/// What a client may follow: its follow's request carries what's asked, and each message of its
/// stream a state.
pub trait Follow: 'static {
    /// What's followed, as a stand-in and a test name it: the read's tool name, `look` or
    /// `accounts`.
    const FOLLOWS: &'static str;
    /// What a follow asks.
    type Asked: Serialize + DeserializeOwned + Send + 'static;
    /// Each state it's sent.
    type State: Clone + Serialize + DeserializeOwned + Send + Sync + 'static;
    /// The follow's request.
    type FollowRequest: prost::Message + Default + Send + 'static;
    /// Each message of the follow's stream.
    type FollowResponse: prost::Message + Default + Send + 'static;

    /// `asked` as the follow's request, or why the wire can't carry it.
    fn follow_request(asked: Self::Asked) -> Result<Self::FollowRequest, Invalid>;
    /// What `request` asks.
    fn follow_input(request: Self::FollowRequest) -> Result<Self::Asked, Invalid>;
    /// `state` as a message of the follow.
    fn follow_response(state: Self::State) -> Self::FollowResponse;
    /// The state `response` carries.
    fn follow_output(response: Self::FollowResponse) -> Result<Self::State, Invalid>;
    /// Opens the follow's stream on `clients`.
    fn open(
        clients: Clients,
        request: Request<Self::FollowRequest>,
    ) -> impl Future<Output = Result<Response<Streaming<Self::FollowResponse>>, Status>> + Send;
}

/// Each read that may be followed, by its service's field of [`Clients`], its follow's method
/// and that RPC's messages: what it asks is the read's input, and each state its output.
macro_rules! follows {
    ($($op:ty => $field:ident $method:ident($request:ident, $response:ident);)+) => {
        $(
            impl Follow for $op {
                const FOLLOWS: &'static str = <$op as Operation>::NAME;
                type Asked = <$op as Operation>::Input;
                type State = <$op as Operation>::Output;
                type FollowRequest = pb::$request;
                type FollowResponse = pb::$response;

                fn follow_request(asked: Self::Asked) -> Result<pb::$request, Invalid> {
                    koyo_rpc::call::converted(asked)
                }

                fn follow_input(request: pb::$request) -> Result<Self::Asked, Invalid> {
                    request.try_into()
                }

                fn follow_response(state: Self::State) -> pb::$response {
                    state.into()
                }

                fn follow_output(response: pb::$response) -> Result<Self::State, Invalid> {
                    response.try_into()
                }

                async fn open(
                    mut clients: Clients,
                    request: Request<pb::$request>,
                ) -> Result<Response<Streaming<pb::$response>>, Status> {
                    clients.$field.$method(request).await
                }
            }
        )+
    };
}

follows! {
    AppStatus => app follow_app_status(FollowAppStatusRequest, FollowAppStatusResponse);
    ProjectList => projects follow_projects(FollowProjectsRequest, FollowProjectsResponse);
    TabList => tabs follow_tabs(FollowTabsRequest, FollowTabsResponse);
    SettingsGet => settings follow_settings(FollowSettingsRequest, FollowSettingsResponse);
}

/// How terminals look in the theme, dark and light, as the Mac draws them: no read's, so
/// followed only.
#[derive(Debug)]
pub struct FollowLook;

impl Follow for FollowLook {
    const FOLLOWS: &'static str = "look";
    type Asked = NoInput;
    type State = Look;
    type FollowRequest = pb::FollowLookRequest;
    type FollowResponse = pb::FollowLookResponse;

    fn follow_request(NoInput {}: NoInput) -> Result<pb::FollowLookRequest, Invalid> {
        Ok(pb::FollowLookRequest {})
    }

    fn follow_input(pb::FollowLookRequest {}: pb::FollowLookRequest) -> Result<NoInput, Invalid> {
        Ok(NoInput {})
    }

    fn follow_response(state: Look) -> pb::FollowLookResponse {
        state.into()
    }

    fn follow_output(response: pb::FollowLookResponse) -> Result<Look, Invalid> {
        response.try_into()
    }

    async fn open(
        mut clients: Clients,
        request: Request<pb::FollowLookRequest>,
    ) -> Result<Response<Streaming<pb::FollowLookResponse>>, Status> {
        clients.settings.follow_look(request).await
    }
}

/// The accounts as the person picks among them: no read's, so followed only.
#[derive(Debug)]
pub struct FollowAccounts;

impl Follow for FollowAccounts {
    const FOLLOWS: &'static str = "accounts";
    type Asked = NoInput;
    type State = PickableAccounts;
    type FollowRequest = pb::FollowAccountsRequest;
    type FollowResponse = pb::FollowAccountsResponse;

    fn follow_request(NoInput {}: NoInput) -> Result<pb::FollowAccountsRequest, Invalid> {
        Ok(pb::FollowAccountsRequest {})
    }

    fn follow_input(pb::FollowAccountsRequest {}: pb::FollowAccountsRequest) -> Result<NoInput, Invalid> {
        Ok(NoInput {})
    }

    fn follow_response(state: PickableAccounts) -> pb::FollowAccountsResponse {
        state.into()
    }

    fn follow_output(response: pb::FollowAccountsResponse) -> Result<PickableAccounts, Invalid> {
        response.try_into()
    }

    async fn open(
        mut clients: Clients,
        request: Request<pb::FollowAccountsRequest>,
    ) -> Result<Response<Streaming<pb::FollowAccountsResponse>>, Status> {
        clients.app.follow_accounts(request).await
    }
}

/// A follow under way: the latest state the app sent, while its stream lasts. Dropping it lets
/// go, and the app stops sending.
#[derive(Debug)]
pub struct Following<F: Follow> {
    latest: watch::Receiver<Option<F::State>>,
    hearing: AbortHandle,
}

impl<F: Follow> Following<F> {
    /// The latest state the app sent; none once the stream ended.
    pub fn latest(&self) -> Option<F::State> {
        self.latest.borrow().clone()
    }

    /// Comes once the stream ended: the app or the connection ended it, or it was let go.
    pub fn ended(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut latest = self.latest.clone();
        async move {
            while latest.borrow_and_update().is_some() {
                if latest.changed().await.is_err() {
                    return;
                }
            }
        }
    }
}

impl<F: Follow> Drop for Following<F> {
    fn drop(&mut self) {
        self.hearing.abort();
    }
}

impl Client {
    /// Follows `F`, asked `asked`: answered once the app sent the state now, then each state
    /// after it is kept as the latest, and `changed` is told, on the runtime.
    ///
    /// # Errors
    /// The app's refusal of the follow; `timeout` when it doesn't send the state now in time;
    /// the connection's end.
    pub fn follow<F: Follow>(
        &self,
        asked: F::Asked,
        changed: impl Fn() + Send + 'static,
    ) -> Result<Following<F>, CallError> {
        let request =
            F::follow_request(asked).map_err(|Invalid(why)| ControlError::invalid_input(why))?;
        let clients = self.clients.clone();
        let opening = async move {
            let mut stream = F::open(clients, Request::new(request)).await?.into_inner();
            let first = stream.message().await?;
            Ok((first, stream))
        };
        let runtime = runtime()?;
        let (first, stream) = runtime
            .block_on(within(CALL_TIMEOUT, opening))
            .map_err(|_elapsed| ControlError::timeout("Koyo didn't answer the follow in time."))?
            .map_err(|status| refused(&status))?;
        let first = first.ok_or_else(CallError::connection_lost)?;
        let first = F::follow_output(first).map_err(|invalid| {
            ControlError::internal(format!("Koyo sent a state this client can't read: {invalid}"))
        })?;
        let (told, latest) = watch::channel(Some(first));
        let hearing = runtime.spawn(hear::<F>(stream, told, changed)).abort_handle();
        Ok(Following { latest, hearing })
    }
}

/// Keeps each state of `stream` in `told`, telling `changed`, until the stream ends; then
/// there's none.
async fn hear<F: Follow>(
    mut stream: Streaming<F::FollowResponse>,
    told: watch::Sender<Option<F::State>>,
    changed: impl Fn() + Send,
) {
    while let Ok(Some(message)) = stream.message().await {
        match F::follow_output(message) {
            Ok(state) => {
                told.send_replace(Some(state));
                changed();
            }
            Err(invalid) => log::warn!("dropping a state this client can't read: {invalid}"),
        }
    }
    told.send_replace(None);
}
