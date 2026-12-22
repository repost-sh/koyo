//! App control as `koyo.app.v1` speaks it: each operation one RPC, typed both ways ([`Rpc`],
//! which the registry gives every operation), the clients of its services on one connection,
//! each call naming its session ([`Clients`]), a blocking client that opens a session and calls
//! and follows in it ([`Client`]), as a Cloud chat's agent through its container's door naming
//! its chat on every call, what it may follow ([`Follow`]), and a session that connects
//! again at the first call after its connection ended ([`Session`]). Every call names its
//! session in [`SESSION_HEADER`], and a changing one may name a [`RequestId`] in
//! [`REQUEST_ID_HEADER`], each read as [`session_named`] and [`request_id`] read them; the app
//! answers a refusal as a status with its `Failure` (`crate::convert::refused` reads it). Where
//! the app runs, it serves on its control folder ([`control_folder`], the `folder` feature's).

mod client;
mod follow;
mod session;

use std::future::Future;
use std::time::Duration;

use koyo_proto::app::v1::app_service_client::AppServiceClient;
use koyo_proto::app::v1::browser_service_client::BrowserServiceClient;
use koyo_proto::app::v1::chats_service_client::ChatsServiceClient;
use koyo_proto::app::v1::desktop_service_client::DesktopServiceClient;
use koyo_proto::app::v1::device_service_client::DeviceServiceClient;
use koyo_proto::app::v1::projects_service_client::ProjectsServiceClient;
use koyo_proto::app::v1::settings_service_client::SettingsServiceClient;
use koyo_proto::app::v1::tabs_service_client::TabsServiceClient;
use koyo_rpc::CHAT_HEADER;
use koyo_rpc::call::Invalid;
use tokio::runtime::Runtime;
use tonic::metadata::AsciiMetadataValue;
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::Channel;
use tonic::{Request, Response, Status};

use crate::convert::refusal;
use crate::operation::malformed_request_id;
use crate::{ControlError, Registered, RequestId};

pub use client::{Answered, Client};
pub use follow::{Follow, FollowAccounts, FollowLook, Following};
pub use session::Session;
#[cfg(feature = "folder")]
pub use folder::{WIRE_VERSION, claim, control_folder, control_folder_here, reach};

/// The app's control folder, where the app runs.
#[cfg(feature = "folder")]
mod folder {
    use std::io;
    use std::path::Path;

    use koyo_daemon::{Claimed, DaemonDir};

    use crate::{CallError, ControlError};

    /// The app's folder of app control in the data folder `data`: its socket,
    /// `control/koyo-control.sock`, its forwarded socket beside it, which the gateway passes the
    /// calls of the pool's devices to, `control/koyo-control.forwarded.sock`, and the lock
    /// beside them, which the app holds while it serves.
    pub fn control_folder(data: &Path) -> DaemonDir {
        DaemonDir::new(data.join("control"), "koyo-control")
    }

    /// The app's folder of app control in the data folder this process sees.
    ///
    /// # Errors
    /// `internal` when this system has no data folder for Koyo.
    pub fn control_folder_here() -> Result<DaemonDir, CallError> {
        let data = koyo_daemon::data_dir().ok_or_else(|| {
            ControlError::internal("This system has no data folder for Koyo. Set KOYO_DATA_DIR.")
        })?;
        Ok(control_folder(&data))
    }

    /// The version of the wire the app serves on its control folder, `koyo.app.v1`: written
    /// beside its socket as a daemon writes its own number.
    pub const WIRE_VERSION: u32 = 1;

    /// Claims the control folder `folder` for the app of `release`, as a daemon claims its own:
    /// its lock, then its build written beside its socket, then the socket.
    ///
    /// # Errors
    /// `AddrInUse` when another Koyo holds it; why the folder couldn't be claimed.
    pub fn claim(folder: &DaemonDir, release: &str) -> io::Result<Claimed> {
        let build = format!("release {release}\n");
        koyo_daemon::claim(folder, "Koyo", (WIRE_VERSION, &build))
    }

    /// A connection to the app whose control folder is `folder`, for
    /// [`Client::open`](super::Client::open).
    ///
    /// # Errors
    /// `app_not_running` when nothing listens there; `internal`, worth another try, when the
    /// socket can't be reached for another cause.
    pub fn reach(folder: &DaemonDir) -> Result<std::os::unix::net::UnixStream, CallError> {
        koyo_daemon::connect(&folder.socket()).map_err(|error| {
            if koyo_daemon::not_running(&error) {
                CallError::app_not_running()
            } else {
                ControlError::internal(format!(
                    "Can't reach Koyo at {}: {error}",
                    folder.socket().display()
                ))
                .retryable(true)
                .into()
            }
        })
    }
}

/// The metadata every call but the session's names its session in, as `Welcome` gave it.
pub const SESSION_HEADER: &str = "koyo-session";
/// The metadata a changing call names its request id in: a repeat with the same id answers as
/// the first did instead of acting again ([`crate::REQUEST_ID_PATTERN`]).
pub const REQUEST_ID_HEADER: &str = "koyo-request-id";
/// How long the app may take to welcome a session: it may be asking the person to allow its
/// client, which waits two minutes.
pub const WELCOME_TIMEOUT: Duration = Duration::from_secs(130);
/// How long a call waits for its answer. A call the person may have to confirm waits
/// [`crate::CONFIRM_TIMEOUT`] longer.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(100);
/// The largest message the app takes: an upload carries paths, not files.
pub const MAX_CALL: usize = 1 << 20;
/// The largest message a client takes: room for a full-page screenshot in base64.
pub const MAX_ANSWER: usize = 32 << 20;

/// The session `request` names in its metadata, when it names one that reads.
pub fn session_named<T>(request: &Request<T>) -> Option<&str> {
    (request.metadata().get(SESSION_HEADER)).and_then(|id| id.to_str().ok())
}

/// The request id `request` names in its metadata, if it names one.
///
/// # Errors
/// A status of `invalid_input` when what it names isn't a request id.
pub fn request_id<T>(request: &Request<T>) -> Result<Option<RequestId>, Status> {
    let Some(named) = request.metadata().get(REQUEST_ID_HEADER) else {
        return Ok(None);
    };
    let named = named.to_str().map_err(|_unreadable| refusal(&malformed_request_id()))?;
    RequestId::parse(named)
        .map(Some)
        .map_err(|error| refusal(&error))
}

/// The runtime a client's calls run on, started now when it isn't yet.
fn runtime() -> Result<&'static Runtime, ControlError> {
    koyo_rpc::runtime().map_err(|error| {
        ControlError::internal(format!("Koyo's client couldn't start its runtime: {error}"))
    })
}

/// An operation as `koyo.app.v1` calls it: its request and response, each read into and from
/// the operation's input and output, and the call of its service that sends it. The registry
/// implements it for every operation.
pub trait Rpc: Registered {
    /// The RPC's request.
    type Request: prost::Message + Default + Send + 'static;
    /// The RPC's response.
    type Response: prost::Message + Default + Send + 'static;

    /// `input` as its request: an input the wire can't carry, as one that gives two things
    /// where the request takes one of them, is [`Invalid`].
    fn request(input: Self::Input) -> Result<Self::Request, Invalid>;
    /// The input `request` carries.
    fn input(request: Self::Request) -> Result<Self::Input, Invalid>;
    /// `output` as its response.
    fn response(output: Self::Output) -> Self::Response;
    /// The output `response` carries.
    fn output(response: Self::Response) -> Result<Self::Output, Invalid>;
    /// Sends `request` on `clients`' service of it.
    fn send(
        clients: Clients,
        request: Request<Self::Request>,
    ) -> impl Future<Output = Result<Response<Self::Response>, Status>> + Send;
}

/// Names a session on every call of a client, and, for a Cloud chat's agent through its
/// container's door, the chat it calls as (`koyo_rpc::CHAT_HEADER`).
#[derive(Clone, Debug)]
pub struct SessionName {
    session: AsciiMetadataValue,
    chat: Option<AsciiMetadataValue>,
}

impl Interceptor for SessionName {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        let metadata = request.metadata_mut();
        metadata.insert(SESSION_HEADER, self.session.clone());
        if let Some(chat) = &self.chat {
            metadata.insert(CHAT_HEADER, chat.clone());
        }
        Ok(request)
    }
}

/// A connection whose every call names its session.
type Named = InterceptedService<Channel, SessionName>;

/// A client of each of `koyo.app.v1`'s services, on one connection, each call naming the
/// connection's session.
#[derive(Clone, Debug)]
pub struct Clients {
    pub app: AppServiceClient<Named>,
    pub settings: SettingsServiceClient<Named>,
    pub projects: ProjectsServiceClient<Named>,
    pub tabs: TabsServiceClient<Named>,
    pub chats: ChatsServiceClient<Named>,
    pub browser: BrowserServiceClient<Named>,
    pub desktop: DesktopServiceClient<Named>,
    pub devices: DeviceServiceClient<Named>,
}

/// A client of each service, sized as the app's messages are, naming the session.
macro_rules! sized {
    ($client:ident, $channel:expr, $session:expr) => {
        $client::with_interceptor($channel.clone(), $session.clone())
            .max_decoding_message_size(MAX_ANSWER)
            .max_encoding_message_size(MAX_CALL)
    };
}

impl Clients {
    /// The services' clients on `channel`, each call naming `session`.
    pub fn on(channel: &Channel, session: &SessionName) -> Clients {
        Clients {
            app: sized!(AppServiceClient, channel, session),
            settings: sized!(SettingsServiceClient, channel, session),
            projects: sized!(ProjectsServiceClient, channel, session),
            tabs: sized!(TabsServiceClient, channel, session),
            chats: sized!(ChatsServiceClient, channel, session),
            browser: sized!(BrowserServiceClient, channel, session),
            desktop: sized!(DesktopServiceClient, channel, session),
            devices: sized!(DeviceServiceClient, channel, session),
        }
    }
}
