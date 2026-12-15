//! A member's request to update (DESIGN 2.2): a process here asks another host's gateway through
//! this gateway's hosts socket, as the app asks, and hears what it says. A gateway of the tests'
//! runs no install, so it says it doesn't update itself; what an updater's steps, a hold, an
//! update already under way, a client a field ahead and the gateway's restart look like on the
//! call are its own tests, with a stand-in updater in the test's process (`updating::tests`).

use koyo_gateway_control::update::{Outcome, Request};
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;

use super::{Host, build};

#[test]
fn a_host_asked_through_the_hosts_socket_says_how_its_update_went() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let pipe = koyo_daemon::connect(&alpha.dir.hosts()).unwrap();
    let asked: pb::UpdateRequest = Request {
        build: build(),
        artifacts: Vec::new(),
        end_terminals: false,
    }
    .into();
    let beta_key = beta.device();
    let said = koyo_rpc::runtime().unwrap().block_on(async move {
        let (channel, _) = koyo_rpc::channel::to_host(pipe, beta_key.as_bytes())
            .await
            .unwrap();
        let mut beta = PoolServiceClient::new(channel);
        let mut said = beta.update(asked).await.unwrap().into_inner();
        let mut heard = Vec::new();
        while let Some(message) = said.message().await.unwrap() {
            heard.push(message);
        }
        heard
    });
    let ended = pb::update_response::Kind::Ended(
        Outcome::Failed("Koyo on this host doesn't update itself.".to_owned()).into(),
    );
    assert_eq!(said, vec![pb::UpdateResponse { kind: Some(ended) }]);
}
