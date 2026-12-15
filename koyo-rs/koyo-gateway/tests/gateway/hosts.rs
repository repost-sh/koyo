//! The hosts socket (DESIGN 1.5): a call a process here makes of another host names it by its key
//! as its `:authority`, and the gateway passes it on over its own connection to that host, where
//! it's a call of this device's. A call it can't pass on says why: a key the pool doesn't hold, a
//! phone, a host that can't be reached, one that proved another key.

use koyo_app_api::stand_in::Heard;
use koyo_gateway_control::{DeviceId, Signer as _};
use koyo_pool_api::convert::refused;
use koyo_pool_api::failure::ErrorCode;
use koyo_proto::app::v1::app_service_client::AppServiceClient;
use koyo_rpc::Caller;
use tonic::Code;
use tonic::transport::Channel;
use tonic_health::pb::HealthCheckRequest;
use tonic_health::pb::health_check_response::ServingStatus;
use tonic_health::pb::health_client::HealthClient;

use super::by_hand::Device;
use super::door::{Pose, ask_status, called, serving_app};
use super::{Host, WAIT};

impl Host {
    /// A channel to `host` through this gateway's hosts socket.
    fn to_host(&self, host: DeviceId) -> Channel {
        let pipe = koyo_daemon::connect(&self.dir.hosts()).unwrap();
        let runtime = koyo_rpc::runtime().unwrap();
        let (channel, _) = runtime
            .block_on(koyo_rpc::channel::to_host(pipe, host.as_bytes()))
            .unwrap();
        channel
    }

    /// What a call of `path` on `host` through this gateway's hosts socket was answered.
    fn call_through(&self, host: DeviceId, path: &str) -> tonic::Status {
        let channel = self.to_host(host);
        koyo_rpc::runtime().unwrap().block_on(called(channel, path))
    }
}

#[test]
fn a_call_reaches_the_host_its_authority_names_as_a_call_of_this_device() {
    let alpha = Host::start("alpha");
    let (beta, app) = serving_app("beta");
    beta.join(&alpha);
    let channel = alpha.to_host(beta.device());
    let (health, refusal) = koyo_rpc::runtime().unwrap().block_on(async move {
        let mut health = HealthClient::new(channel.clone());
        let health = health.check(HealthCheckRequest::default()).await.unwrap();
        let mut app = AppServiceClient::with_interceptor(channel, Pose);
        (health.into_inner().status, ask_status(&mut app).await)
    });
    assert_eq!(health, ServingStatus::Serving as i32);
    assert_eq!(refusal.message(), "the stand-in answers nothing");
    let caller = std::iter::from_fn(|| app.next_within(WAIT)).find_map(|heard| match heard {
        Heard::Call(call) => Some(call.caller),
        Heard::Open(_) | Heard::Follow(_) => None,
    });
    assert_eq!(caller, Some(Caller::Device(alpha.device().to_string())));
}

#[test]
fn a_call_to_a_key_the_pool_doesnt_hold_or_to_a_phone_is_refused() {
    let alpha = Host::start("alpha");
    let stranger = Device::new();
    let unknown = alpha.call_through(stranger.device(), "/grpc.health.v1.Health/Check");
    assert_eq!(unknown.code(), Code::NotFound, "{unknown:?}");
    assert_eq!(refused(&unknown).code, ErrorCode::UnknownDevice);
    let phone = Device::new();
    phone.join(&alpha);
    let not_a_host = alpha.call_through(phone.device(), "/grpc.health.v1.Health/Check");
    assert_eq!(
        not_a_host.code(),
        Code::FailedPrecondition,
        "{not_a_host:?}"
    );
    assert_eq!(refused(&not_a_host).code, ErrorCode::NotAHost);
}

#[test]
fn a_host_that_cant_be_reached_or_proves_another_key_says_so() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let (beta_key, address) = (beta.device(), beta.address());
    beta.stop();
    let unreached = alpha.call_through(beta_key, "/grpc.health.v1.Health/Check");
    assert_eq!(unreached.code(), Code::Unavailable, "{unreached:?}");
    assert_eq!(refused(&unreached).code, ErrorCode::Unreachable { address });

    let delta = Host::new("delta");
    delta.launch(address.port());
    let wrong = alpha.call_through(beta_key, "/grpc.health.v1.Health/Check");
    assert_eq!(wrong.code(), Code::FailedPrecondition, "{wrong:?}");
    assert_eq!(
        refused(&wrong).code,
        ErrorCode::WrongKey {
            found: delta.device()
        }
    );
}
