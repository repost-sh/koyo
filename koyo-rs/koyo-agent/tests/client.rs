//! The client against the compiled host, for what its wire says when it refuses a call, goes, or
//! lacks a call a newer client makes; and against a stand-in host, for stopping a host of
//! another build.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

#[path = "support/clients.rs"]
#[expect(dead_code, reason = "each test crate builds what it needs of these")]
mod clients;
#[expect(dead_code, reason = "each test crate builds what it needs of these")]
mod support;

use std::path::Path;
use std::time::{Duration, Instant};

use clients::real;
use koyo_agent::HOST_VERSION;
use koyo_agent::client::{self, ClientError};
use koyo_agent::failure::Code;
use koyo_agent::ids::ThreadId;
use koyo_agent::methods::{ThreadParams, ThreadsRead};
use koyo_frame::{Behind, Side};
use koyo_proto::chat::v1 as pb;
use support::{RELEASE, done, scratch, stand_in_of};
use tonic::client::Grpc;
use tonic::codegen::http::uri::PathAndQuery;
use tonic::{Code as Status, Request};
use tonic_prost::ProstCodec;

fn unknown_thread() -> ThreadParams {
    ThreadParams {
        thread_id: ThreadId("0193a2f0-6c1e-7b3a-9f21-4d5e6f708192".into()),
    }
}

#[test]
fn a_refusal_reads_with_its_code_and_a_host_gone_closes_the_client() {
    let dir = scratch();
    let own = real(&dir);
    let client = own.session().client().unwrap();

    let refused = client.call::<ThreadsRead>(unknown_thread());
    assert!(
        matches!(&refused, Err(ClientError::Failed(failure)) if failure.code == Code::ThreadNotFound),
        "{refused:?}"
    );

    own.stop_for_good().unwrap();
    let limit = Instant::now() + Duration::from_secs(5);
    while !client.is_closed() {
        assert!(Instant::now() < limit, "the client didn't see its host go");
        std::thread::park_timeout(Duration::from_millis(20));
    }
    let after = client.call::<ThreadsRead>(unknown_thread());
    assert!(matches!(after, Err(ClientError::Closed)), "{after:?}");
}

/// A request of a schema one field ahead of the host's: a field the host's has no number for.
#[derive(Clone, PartialEq, prost::Message)]
struct Ahead {
    #[prost(string, tag = "15")]
    later: String,
}

/// Calls `method` of the chat service of the host in `dir` as a client of a schema ahead of
/// its own, and gives its status, or the build it answers with.
fn ahead(socket: &Path, method: &'static str) -> Result<u32, tonic::Status> {
    let runtime = koyo_rpc::runtime().unwrap();
    let stream = koyo_daemon::connect(socket).unwrap();
    let (channel, _ended) = runtime.block_on(koyo_rpc::channel::on(stream)).unwrap();
    let path = PathAndQuery::from_static(method);
    runtime.block_on(async move {
        let mut grpc = Grpc::new(channel);
        grpc.ready().await.unwrap();
        let request = Request::new(Ahead {
            later: "a field the host doesn't know".into(),
        });
        let codec = ProstCodec::<Ahead, pb::GetHostStatusResponse>::default();
        let answer = grpc.unary(request, path, codec).await?;
        Ok(answer.into_inner().version)
    })
}

#[test]
fn a_client_one_field_and_one_call_ahead_reads_the_host_as_behind() {
    let dir = scratch();
    let own = real(&dir);
    own.session().client().unwrap();

    let known = ahead(&dir.socket(), "/koyo.chat.v1.ChatService/GetHostStatus");
    assert_eq!(
        known.unwrap(),
        HOST_VERSION,
        "a field it doesn't know is passed over"
    );

    let lacked = ahead(&dir.socket(), "/koyo.chat.v1.ChatService/GetThreadDigest").unwrap_err();
    assert_eq!(lacked.code(), Status::Unimplemented, "{lacked:?}");
    let read = ClientError::of(&lacked, RELEASE);
    let behind = Behind {
        side: Side::Host,
        needs: RELEASE.to_owned(),
    };
    assert!(
        matches!(&read, ClientError::Behind(said) if *said == behind),
        "{read:?}"
    );
    assert_eq!(read.to_string(), "This host needs Koyo 1.0.0 or later");
    own.stop_for_good().unwrap();
}

#[test]
fn a_host_of_another_build_is_asked_to_shut_down_and_stops_listening() {
    let dir = scratch();
    let host = stand_in_of(&dir, HOST_VERSION + 1, done);
    client::stop_host(&dir, RELEASE).unwrap();
    assert_eq!(host.methods(), ["Shutdown"]);
    assert!(koyo_daemon::connect(&dir.socket()).is_err());
    client::stop_host(&dir, RELEASE).unwrap();
}

#[test]
fn the_host_starts_for_its_koyo_with_only_the_environment_it_needs_in_its_folder() {
    let dir = koyo_daemon::agent_host::dir(Path::new("/data"));
    assert_eq!(dir.socket(), Path::new("/data/agents/host.sock"));
    assert_eq!(
        koyo_daemon::agent_host::machine_file(&dir),
        Path::new("/data/agents/machine.json")
    );
    let koyo = Path::new("/Applications/Koyo.app/Contents/MacOS/koyo");
    let command = client::host_command(Path::new("/app/koyo-agent-host"), koyo, &[], &dir);
    assert_eq!(command.get_current_dir(), Some(Path::new("/data/agents")));
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(args, ["--koyo", "/Applications/Koyo.app/Contents/MacOS/koyo"]);
    let kept: Vec<_> = command
        .get_envs()
        .map(|(name, _)| name.to_owned())
        .collect();
    assert!(kept.iter().all(|name| {
        [
            "HOME",
            "USER",
            "LOGNAME",
            "SHELL",
            "TMPDIR",
            "LANG",
            "KOYO_DATA_DIR",
            "KOYO_LOG",
            "KOYO_AGENT_PROVIDER",
        ]
        .iter()
        .any(|kept| name == kept)
    }));
}
