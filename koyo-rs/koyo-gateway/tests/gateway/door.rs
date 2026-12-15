//! The front door (DESIGN 1.3, 1.4): a member's call of a package the gateway passes on reaches
//! its daemon naming the member in `koyo-caller`, whatever the call named itself; a stranger may
//! join and ask after the gateway's health, and is refused anything else; a package or a call the
//! gateway lacks answers `UNIMPLEMENTED`, as a client a call ahead of it hears; a daemon that
//! isn't running is `UNAVAILABLE` `SERVICE_DOWN`.

use std::sync::Arc;

use koyo_app_api::rpc::control_folder;
use koyo_app_api::stand_in::{Answer, Heard, StandIn};
use koyo_app_api::{ClientInfo, ControlError, Introduction, Scope};
use koyo_gateway_control::Signer as _;
use koyo_pool_api::convert::refused;
use koyo_pool_api::failure::ErrorCode;
use koyo_proto::app::v1 as app;
use koyo_proto::app::v1::app_service_client::AppServiceClient;
use koyo_rpc::{CALLER_HEADER, Caller};
use tonic::service::interceptor::InterceptedService;
use tonic::transport::Channel;
use tonic::{Code, Request, Status};
use tonic_health::pb::HealthCheckRequest;
use tonic_health::pb::health_check_response::ServingStatus;
use tonic_health::pb::health_client::HealthClient;

use super::by_hand::Device;
use super::{Host, WAIT};

/// A gateway passing its members' calls of `koyo.app.v1` to a stand-in of the Mac's app on a
/// control folder of its own, welcoming every session and refusing every call, which it says it
/// heard.
pub fn serving_app(name: &'static str) -> (Host, StandIn) {
    let mut host = Host::new(name);
    let folder = control_folder(&host.root);
    let refuse: Answer = Arc::new(|_| Err(ControlError::internal("the stand-in answers nothing")));
    let app = StandIn::start(&folder, Scope::DEVICE.to_vec(), refuse).unwrap();
    host.forwards.push(("koyo.app.v1", folder.forwarded()));
    host.launch(0);
    (host, app)
}

/// What a test device says it is in every call: a device it isn't.
const POSING: &str = "device 00ff";

/// Names [`POSING`] as every call's caller.
#[derive(Clone)]
pub struct Pose;

impl tonic::service::Interceptor for Pose {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        (request.metadata_mut()).insert(CALLER_HEADER, POSING.parse().unwrap());
        Ok(request)
    }
}

/// The status a call of `path` with nothing in it is answered on `channel`.
pub async fn called(channel: Channel, path: &str) -> Status {
    let mut grpc = tonic::client::Grpc::new(channel);
    grpc.ready().await.unwrap();
    let codec = tonic_prost::ProstCodec::<(), ()>::default();
    let path = path.parse().unwrap();
    grpc.unary(Request::new(()), path, codec).await.unwrap_err()
}

/// Opens a session on `app`, and asks the app's status in it: what it answered.
pub async fn ask_status(app: &mut AppServiceClient<InterceptedService<Channel, Pose>>) -> Status {
    let introduction = Introduction::new(ClientInfo {
        name: "phone".into(),
        version: "test".into(),
    });
    let asked = app::OpenSessionRequest::from(introduction);
    let mut session = app.open_session(asked).await.unwrap().into_inner();
    let first = session.message().await.unwrap().unwrap();
    let Some(app::open_session_response::Kind::Welcome(welcome)) = first.kind else {
        panic!("no welcome: {first:?}");
    };
    let mut asked = Request::new(app::GetAppStatusRequest {});
    (asked.metadata_mut()).insert("koyo-session", welcome.session.parse().unwrap());
    app.get_app_status(asked).await.unwrap_err()
}

#[test]
fn a_members_call_reaches_its_daemon_naming_the_member_whatever_it_named() {
    let (alpha, app) = serving_app("alpha");
    let phone = Device::new();
    phone.join(&alpha);
    let dialed = phone.dial(&alpha).unwrap();
    let runtime = koyo_rpc::runtime().unwrap();
    let refused = runtime.block_on(async move {
        let mut client = AppServiceClient::with_interceptor(dialed.channel, Pose);
        ask_status(&mut client).await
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
    assert_eq!(call.caller, Caller::Device(phone.device().to_string()));
}

#[test]
fn a_stranger_may_join_and_ask_after_health_and_is_refused_anything_else() {
    let (alpha, _app) = serving_app("alpha");
    let stranger = Device::new();
    let dialed = stranger.dial(&alpha).unwrap();
    let runtime = koyo_rpc::runtime().unwrap();
    let (passed, pooled, health) = runtime.block_on(async move {
        let passed = called(
            dialed.channel.clone(),
            "/koyo.app.v1.AppService/GetAppStatus",
        )
        .await;
        let pooled = called(
            dialed.channel.clone(),
            "/koyo.pool.v1.PoolService/RemoveDevice",
        )
        .await;
        let mut health = HealthClient::new(dialed.channel);
        let checked = health.check(HealthCheckRequest::default()).await.unwrap();
        (passed, pooled, checked.into_inner().status)
    });
    for refusal in [&passed, &pooled] {
        assert_eq!(refusal.code(), Code::PermissionDenied, "{refusal:?}");
        assert_eq!(refused(refusal).code, ErrorCode::NotInPool);
    }
    assert_eq!(health, ServingStatus::Serving as i32);
    assert_eq!(
        alpha.members().len(),
        1,
        "the stranger's calls made it a member"
    );
}

#[test]
fn a_package_or_a_call_the_gateway_lacks_is_unimplemented() {
    let (alpha, _app) = serving_app("alpha");
    let phone = Device::new();
    phone.join(&alpha);
    let dialed = phone.dial(&alpha).unwrap();
    let runtime = koyo_rpc::runtime().unwrap();
    let (unoffered, ahead) = runtime.block_on(async move {
        let unoffered = called(dialed.channel.clone(), "/koyo.term.v1.TermService/Watch").await;
        let ahead = called(dialed.channel, "/koyo.pool.v1.PoolService/Later").await;
        (unoffered, ahead)
    });
    assert_eq!(unoffered.code(), Code::Unimplemented, "{unoffered:?}");
    assert_eq!(ahead.code(), Code::Unimplemented, "{ahead:?}");
}

#[test]
fn a_daemon_that_isnt_running_is_service_down() {
    let mut alpha = Host::new("alpha");
    let socket = alpha.root.join("gone.forwarded.sock");
    alpha.forwards.push(("koyo.app.v1", socket));
    alpha.launch(0);
    let phone = Device::new();
    phone.join(&alpha);
    let dialed = phone.dial(&alpha).unwrap();
    let runtime = koyo_rpc::runtime().unwrap();
    let down = runtime.block_on(called(
        dialed.channel,
        "/koyo.app.v1.AppService/GetAppStatus",
    ));
    assert_eq!(down.code(), Code::Unavailable, "{down:?}");
    assert_eq!(
        refused(&down).code,
        ErrorCode::ServiceDown {
            package: "koyo.app.v1".to_owned()
        }
    );
    assert!(down.message().contains("gone"), "{down:?}");
}
