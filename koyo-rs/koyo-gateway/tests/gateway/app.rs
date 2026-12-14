//! The Mac's app as a device reaches it through the gateway (`Service::App`): each call passed
//! on to the app's forwarded socket naming the device the hello proved, in `koyo-caller`,
//! whatever the call named itself; and the device's removal closing what it had open.

use std::os::unix::net::UnixStream;
use std::sync::Arc;

use koyo_app_api::rpc::control_folder;
use koyo_app_api::stand_in::{Answer, Heard, StandIn};
use koyo_app_api::{ClientInfo, ControlError, Introduction, Scope};
use koyo_gateway_control::Service;
use koyo_proto::app::v1 as pb;
use koyo_proto::app::v1::app_service_client::AppServiceClient;
use koyo_rpc::channel::Ended;
use koyo_rpc::{CALLER_HEADER, Caller};
use tonic::service::interceptor::InterceptedService;
use tonic::transport::Channel;
use tonic::{Request, Status};

use super::{Host, WAIT};

/// A gateway offering its Mac's app: a stand-in of the app on a control folder of its own,
/// welcoming every session and refusing every call, which it says it heard.
fn serving_app(name: &'static str) -> (Host, StandIn) {
    let mut host = Host::new(name);
    let folder = control_folder(&host.root);
    let refuse: Answer = Arc::new(|_| Err(ControlError::internal("the stand-in answers nothing")));
    let app = StandIn::start(&folder, Scope::DEVICE.to_vec(), refuse).unwrap();
    host.services.push((Service::App, folder.forwarded()));
    host.launch(0);
    (host, app)
}

/// What a test device says it is in every call: a device it isn't.
const POSING: &str = "device 00ff";

/// The app's client on `pipe`, every call naming [`POSING`] as its caller, and the connection's
/// end.
async fn posing(pipe: UnixStream) -> (AppServiceClient<InterceptedService<Channel, Pose>>, Ended) {
    let (channel, ended) = koyo_rpc::channel::on(pipe).await.unwrap();
    (AppServiceClient::with_interceptor(channel, Pose), ended)
}

/// Names [`POSING`] as every call's caller.
#[derive(Clone)]
struct Pose;

impl tonic::service::Interceptor for Pose {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        (request.metadata_mut()).insert(CALLER_HEADER, POSING.parse().unwrap());
        Ok(request)
    }
}

/// Opens a session as `name` on `app`: the session's id, its stream kept open.
async fn open(
    app: &mut AppServiceClient<InterceptedService<Channel, Pose>>,
    name: &str,
) -> (String, tonic::Streaming<pb::OpenSessionResponse>) {
    let introduction = Introduction::new(ClientInfo {
        name: name.into(),
        version: "test".into(),
    });
    let asked = pb::OpenSessionRequest::from(introduction);
    let mut stream = app.open_session(asked).await.unwrap().into_inner();
    let first = stream.message().await.unwrap().unwrap();
    let Some(pb::open_session_response::Kind::Welcome(welcome)) = first.kind else {
        panic!("no welcome: {first:?}");
    };
    (welcome.session, stream)
}

#[test]
fn an_app_call_is_passed_on_naming_the_device_whatever_it_named() {
    let (alpha, app) = serving_app("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let pipe = beta.client().open(alpha.device(), Service::App).unwrap();
    let runtime = koyo_rpc::runtime().unwrap();
    let refused = runtime.block_on(async move {
        let (mut client, _ended) = posing(pipe).await;
        let (session, _kept) = open(&mut client, "beta").await;
        let mut asked = Request::new(pb::GetAppStatusRequest {});
        (asked.metadata_mut()).insert("koyo-session", session.parse().unwrap());
        client.get_app_status(asked).await.unwrap_err()
    });
    assert_eq!(refused.message(), "the stand-in answers nothing");
    let mut heard = std::iter::from_fn(|| app.next_within(WAIT));
    let call = heard
        .find_map(|heard| match heard {
            Heard::Call(call) => Some(call),
            Heard::Open(_) | Heard::Follow(_) => None,
        })
        .expect("the app heard the call");
    assert_eq!(call.operation, "app_status");
    assert_eq!(call.caller, Caller::Device(beta.device().to_string()));
}

#[test]
fn a_removed_devices_calls_to_the_app_are_closed() {
    let (alpha, _app) = serving_app("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let pipe = beta.client().open(alpha.device(), Service::App).unwrap();
    let runtime = koyo_rpc::runtime().unwrap();
    let (client, ended, kept) = runtime.block_on(async move {
        let (mut client, ended) = posing(pipe).await;
        let (_, kept) = open(&mut client, "beta").await;
        (client, ended, kept)
    });
    assert!(!ended.is_ended());
    alpha.client().remove(beta.device()).unwrap();
    let closed = runtime.block_on(koyo_rpc::call::within(WAIT, ended.wait()));
    assert!(closed.is_ok(), "the passed-on connection stayed open");
    drop((client, kept));
}
