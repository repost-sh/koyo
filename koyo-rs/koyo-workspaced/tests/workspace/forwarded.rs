//! The service's forwarded socket, where the gateway passes the pool's devices' calls, each
//! naming its caller in `koyo-caller`: a call that names one is served as any is, and one that
//! names none is refused.

use koyo_proto::workspace::v1 as pb;
use koyo_proto::workspace::v1::workspace_service_client::WorkspaceServiceClient;
use koyo_rpc::CALLER_HEADER;
use tonic::{Code, Request};

use crate::Host;

#[test]
fn a_forwarded_call_is_served_when_it_names_its_caller_and_refused_when_it_doesnt() {
    let host = Host::new();
    host.client().projects().unwrap();
    let pipe = koyo_daemon::connect(&host.own.dir().daemon().forwarded()).unwrap();
    let (named, unnamed) = koyo_rpc::runtime().unwrap().block_on(async move {
        let (channel, _) = koyo_rpc::channel::on(pipe).await.unwrap();
        let mut client = WorkspaceServiceClient::new(channel);
        let mut asked = Request::new(pb::ListProjectsRequest {});
        (asked.metadata_mut()).insert(CALLER_HEADER, "device 00ff".parse().unwrap());
        let named = client.list_projects(asked).await;
        let unnamed = client.list_projects(pb::ListProjectsRequest {}).await;
        (named, unnamed)
    });
    assert!(
        named.is_ok(),
        "a call naming its caller was refused: {named:?}"
    );
    let refused = unnamed.unwrap_err();
    assert_eq!(refused.code(), Code::Unauthenticated, "{refused:?}");
}
