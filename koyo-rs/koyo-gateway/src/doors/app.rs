//! A Cloud chat's calls of Koyo's app through its container's door (DESIGN 4, part D). Each names
//! its chat in `koyo-chat`; the gateway asks the agent host which device's window acts for that
//! chat (`ChatService.GetActingWindow`), which also refuses a chat that isn't the container's, and
//! passes the call on over its own connection to that device, the chat it asked of written in
//! `koyo-chat`. That device's gateway names this one as the caller, and its app admits the call
//! as the chat's agent while its window shows the chat on this host. The answer comes back as it
//! is.
//!
//! With no window acting for the chat, the call is answered as an app that isn't there is:
//! `UNAVAILABLE` `SERVICE_DOWN`, in the agent host's words. A call that names no chat is
//! `INVALID_ARGUMENT`; the agent host's other refusals, as a chat of another container's, come
//! back as it said them.

use std::sync::Arc;
use std::time::Duration;

use hyper::Request;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use koyo_chat_api::failure::Code;
use koyo_daemon::agent_host;
use koyo_gateway_control::DeviceId;
use koyo_pool_api::convert::refusal;
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_proto::chat::v1 as pb;
use koyo_proto::chat::v1::chat_service_client::ChatServiceClient;
use koyo_rpc::call::deadline;
use koyo_rpc::{CALLER_HEADER, CHAT_HEADER, DoorChat};
use tonic::Status;
use tonic::body::Body;
use tower::ServiceExt as _;

use crate::gateway::Gateway;

/// How long the agent host may take to say which window acts for a chat.
const ASK_WITHIN: Duration = Duration::from_secs(10);

/// The answer to `request`, a call of Koyo's app through the door of the container `container`.
pub async fn pass(
    gateway: &Arc<Gateway>,
    container: &str,
    mut request: Request<Incoming>,
) -> hyper::Response<Body> {
    let named = (request.headers().get(CHAT_HEADER))
        .and_then(|value| value.to_str().ok())
        .map(str::parse::<DoorChat>);
    let chat = match named {
        Some(Ok(chat)) => chat,
        Some(Err(unread)) => return Status::invalid_argument(unread).into_http(),
        None => {
            let unnamed = format!(
                "A call of Koyo's app through a container's door names its chat in {CHAT_HEADER}."
            );
            return Status::invalid_argument(unnamed).into_http();
        }
    };
    let device = match acting(gateway, container, &chat).await {
        Ok(device) => device,
        Err(refused) => return refused.into_http(),
    };
    let (channel, address) = match gateway.out.channel(gateway, device).await {
        Ok(connected) => connected,
        Err(failure) => return refusal(&failure).into_http(),
    };
    let headers = request.headers_mut();
    headers.remove(CALLER_HEADER);
    match HeaderValue::from_str(&chat.header()) {
        Ok(header) => drop(headers.insert(CHAT_HEADER, header)),
        Err(error) => return Status::internal(error.to_string()).into_http(),
    }
    match channel.oneshot(request.map(Body::new)).await {
        Ok(response) => response,
        Err(error) => {
            let gone = Failure::new(
                ErrorCode::Unreachable { address },
                format!("The connection to {device} ended: {error}"),
            );
            refusal(&gone).into_http()
        }
    }
}

/// The device whose window acts for `chat`, of the container `container`, as the agent host of
/// the gateway's data folder says; or the refusal the call is answered with.
async fn acting(gateway: &Gateway, container: &str, chat: &DoorChat) -> Result<DeviceId, Status> {
    let root = gateway.config.dir.root();
    let host = agent_host::dir(root.parent().unwrap_or(root));
    let down = |error: &dyn std::fmt::Display| {
        let failure = Failure::new(
            ErrorCode::ServiceDown {
                package: "koyo.chat.v1".to_owned(),
            },
            format!("The agent host isn't running on this host: {error}"),
        );
        refusal(&failure)
    };
    let stream = tokio::net::UnixStream::connect(koyo_daemon::socket_address(&host.socket()))
        .await
        .and_then(tokio::net::UnixStream::into_std)
        .map_err(|error| down(&error))?;
    let (channel, _ended) = (koyo_rpc::channel::on(stream).await).map_err(|error| down(&error))?;
    let asked = pb::GetActingWindowRequest {
        container: container.to_owned(),
        chat: Some(match chat {
            DoorChat::Chat(id) => pb::get_acting_window_request::Chat::ThreadId(id.clone()),
            DoorChat::Cli(id) => pb::get_acting_window_request::Chat::CliChatId(id.clone()),
        }),
    };
    let answered = ChatServiceClient::new(channel)
        .get_acting_window(deadline(asked, ASK_WITHIN))
        .await;
    let device = match answered {
        Ok(answer) => answer.into_inner().device,
        Err(status) => return Err(no_window(status)),
    };
    let key: [u8; 32] = device
        .as_ref()
        .try_into()
        .map_err(|_short| Status::internal("The agent host named a window's device by no key."))?;
    Ok(DeviceId::from_bytes(key))
}

/// What the call is answered when the agent host refused to say which window acts: no window
/// acting is an app that isn't there, in the agent host's words; any other refusal as it is.
fn no_window(status: Status) -> Status {
    if koyo_chat_api::convert::failure::refused(&status).code != Code::AppNotRunning {
        return status;
    }
    let failure = Failure::new(
        ErrorCode::ServiceDown {
            package: "koyo.app.v1".to_owned(),
        },
        status.message(),
    );
    refusal(&failure)
}
