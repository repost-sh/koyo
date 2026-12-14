//! What a client follows: a read whose answer the app sends as the follow starts, then again
//! each time it differs from the last it sent ([`Follow`], which `app_status`, `project_list`,
//! `tab_list` and `settings_get` are). A [`Following`] keeps the latest state the app sent, and
//! tells its caller each time another came, until the caller lets go of it, or the app or the
//! connection ends its stream.

use std::future::Future;

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, within};
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tonic::{Request, Response, Status, Streaming};

use super::{CALL_TIMEOUT, Client, Clients, Rpc, runtime};
use crate::convert::refused;
use crate::ops::app::AppStatus;
use crate::ops::project::ProjectList;
use crate::ops::settings::SettingsGet;
use crate::ops::tab::TabList;
use crate::{CallError, ControlError};

/// A read a client may follow as well as call: its follow's request carries the read's input,
/// and each message of its stream the read's output.
pub trait Follow: Rpc + 'static {
    /// The follow's request.
    type FollowRequest: prost::Message + Default + Send + 'static;
    /// Each message of the follow's stream.
    type FollowResponse: prost::Message + Default + Send + 'static;

    /// `input` as the follow's request, or why the wire can't carry it.
    fn follow_request(input: Self::Input) -> Result<Self::FollowRequest, Invalid>;
    /// The input `request` carries.
    fn follow_input(request: Self::FollowRequest) -> Result<Self::Input, Invalid>;
    /// `output` as a message of the follow.
    fn follow_response(output: Self::Output) -> Self::FollowResponse;
    /// The output `response` carries.
    fn follow_output(response: Self::FollowResponse) -> Result<Self::Output, Invalid>;
    /// Opens the follow's stream on `clients`.
    fn open(
        clients: Clients,
        request: Request<Self::FollowRequest>,
    ) -> impl Future<Output = Result<Response<Streaming<Self::FollowResponse>>, Status>> + Send;
}

/// Each read that may be followed, by its service's field of [`Clients`], its follow's method
/// and that RPC's messages.
macro_rules! follows {
    ($($op:ty => $field:ident $method:ident($request:ident, $response:ident);)+) => {
        $(
            impl Follow for $op {
                type FollowRequest = pb::$request;
                type FollowResponse = pb::$response;

                fn follow_request(input: Self::Input) -> Result<pb::$request, Invalid> {
                    koyo_rpc::call::converted(input)
                }

                fn follow_input(request: pb::$request) -> Result<Self::Input, Invalid> {
                    request.try_into()
                }

                fn follow_response(output: Self::Output) -> pb::$response {
                    output.into()
                }

                fn follow_output(response: pb::$response) -> Result<Self::Output, Invalid> {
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

/// A follow under way: the latest state the app sent, while its stream lasts. Dropping it lets
/// go, and the app stops sending.
#[derive(Debug)]
pub struct Following<F: Follow> {
    latest: watch::Receiver<Option<F::Output>>,
    hearing: AbortHandle,
}

impl<F: Follow> Following<F> {
    /// The latest state the app sent; none once the stream ended.
    pub fn latest(&self) -> Option<F::Output> {
        self.latest.borrow().clone()
    }
}

impl<F: Follow> Drop for Following<F> {
    fn drop(&mut self) {
        self.hearing.abort();
    }
}

impl Client {
    /// Follows `F`, asked as `input`: answered once the app sent the state now, then each state
    /// after it is kept as the latest, and `changed` is told, on the runtime.
    ///
    /// # Errors
    /// The app's refusal of the follow; `timeout` when it doesn't send the state now in time;
    /// the connection's end.
    pub fn follow<F: Follow>(
        &self,
        input: F::Input,
        changed: impl Fn() + Send + 'static,
    ) -> Result<Following<F>, CallError> {
        let request =
            F::follow_request(input).map_err(|Invalid(why)| ControlError::invalid_input(why))?;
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
    told: watch::Sender<Option<F::Output>>,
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
