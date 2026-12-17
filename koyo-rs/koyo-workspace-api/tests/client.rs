//! The client against a service of the test's own, served as a daemon serves its own on the other
//! end of a socket pair: what it makes of a call the service lacks, of a follow's states and of
//! the service hanging up; and a session with it, which connects again once it did.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::RecvTimeoutError;
use koyo_frame::{Behind, Side};
use koyo_proto::workspace::v1 as pb;
use koyo_proto::workspace::v1::workspace_service_server::{
    WorkspaceService, WorkspaceServiceServer,
};
use koyo_rpc::{Accepted, Origin};
use koyo_workspace_api::{Client, ClientError, Head, Key, Listing, Notice, Project, Session, Worktree, WorktreeId};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::{Stream, StreamExt as _};
use tonic::service::Routes;
use tonic::{Request, Response, Status, Streaming};

const WAIT: Duration = Duration::from_secs(10);

/// A stream of a stand-in's answers.
type Answers<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send>>;

/// A client of a server set as every daemon's is, serving `service` if it's given, else none of
/// the workspace service; the server's end of their connection, which hangs up when shut; and
/// what the server is handed connections through, which it serves while it's kept.
fn served(service: Option<StandIn>) -> (Client, UnixStream, Accepted<Origin>) {
    let (client, server) = UnixStream::pair().unwrap();
    let held = server.try_clone().unwrap();
    let accepted = koyo_rpc::serve::standing(move |_: &Origin| match &service {
        Some(service) => Routes::new(WorkspaceServiceServer::new(service.clone())),
        None => Routes::default(),
    })
    .unwrap();
    accepted.hand(server, Origin::Here).unwrap();
    (Client::on(client, "1.9.0").unwrap(), held, accepted)
}

/// A call the service lacks says the host is behind, and the release it needs: the client's.
#[test]
fn a_service_that_lacks_a_call_is_behind_and_needs_the_client_s_release() {
    let (client, _held, _serving) = served(None);
    match client.projects() {
        Err(ClientError::Behind(behind)) => assert_eq!(
            behind,
            Behind {
                side: Side::Host,
                needs: "1.9.0".into(),
            }
        ),
        other => panic!("not told the service is behind: {other:?}"),
    }
}

fn project(name: &str) -> Project {
    Project {
        path: format!("/src/{name}").into(),
        key: Key::Minted { id: name.into() },
        name: name.into(),
    }
}

/// A follow's states reach its receiver, the first as it is now, while calls are answered beside
/// it; when the service hangs up, the follow ends and a call fails as closed.
#[test]
fn states_reach_their_follower_and_answers_their_callers_until_the_service_hangs_up() {
    let (client, held, _serving) = served(Some(StandIn::default()));
    let (projects, _following) = client.follow_projects().unwrap();
    assert_eq!(projects.recv_timeout(WAIT).unwrap(), [project("app")]);
    assert_eq!(
        projects.recv_timeout(WAIT).unwrap(),
        [project("app"), project("site")]
    );
    assert_eq!(client.projects().unwrap(), [project("app")]);

    held.shutdown(Shutdown::Both).unwrap();
    assert_eq!(
        projects.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
    let again = client.projects();
    assert!(matches!(again, Err(ClientError::Closed)), "{again:?}");
}

/// A session's follow answers the state now and tells its subscribers each state after; when the
/// service hangs up, they're told its connection ended, and the next call connects again and
/// follows anew.
#[test]
fn a_session_says_its_connection_ended_and_connects_again_at_the_next_call() {
    let routes = |_: &Origin| Routes::new(WorkspaceServiceServer::new(StandIn::default()));
    let accepted = koyo_rpc::serve::standing(routes).unwrap();
    let held = Arc::new(Mutex::new(Vec::new()));
    let holding = Arc::clone(&held);
    let session = Session::new(move || {
        let (client, server) = UnixStream::pair()?;
        holding.lock().unwrap().push(server.try_clone()?);
        accepted.hand(server, Origin::Here)?;
        Client::on(client, "1.9.0")
    });
    let notices = session.subscribe();
    let grown = Notice::Projects(vec![project("app"), project("site")]);
    assert_eq!(session.follow_projects().unwrap(), [project("app")]);
    assert_eq!(notices.recv_timeout(WAIT), Ok(grown.clone()));
    let first = session.client().unwrap();

    for server in held.lock().unwrap().drain(..) {
        server.shutdown(Shutdown::Both).unwrap();
    }
    assert_eq!(notices.recv_timeout(WAIT), Ok(Notice::Disconnected));
    assert!(first.is_closed(), "its client says its connection ended");
    assert_eq!(session.follow_projects().unwrap(), [project("app")], "on a new connection");
    assert_eq!(notices.recv_timeout(WAIT), Ok(grown));
    assert!(!session.client().unwrap().is_closed());
}

fn worktree(id: &str, branch: &str) -> Worktree {
    Worktree {
        id: WorktreeId(id.to_owned()),
        path: format!("/src/app-{branch}").into(),
        head: Head::Branch(branch.to_owned()),
        main: branch == "main",
        moves: 0,
        moving: None,
        container: None,
    }
}

/// When a follow stream ends on its own while the transport stays open (as when `koyo-workspaced`
/// restarts behind a gateway TLS connection), the session tells its subscribers `Disconnected` and
/// re-opens the stream on the next follow call so later worktree additions still arrive.
#[test]
fn a_session_recovers_when_a_follow_stream_ends_on_an_open_connection() {
    let streams = Arc::new(Mutex::new(Vec::new()));
    let service = StandIn {
        worktree_streams: Arc::clone(&streams),
    };
    let (shared, _held, _serving) = served(Some(service));
    let session = Session::new(move || Ok(shared.clone()));
    let notices = session.subscribe();
    let app = std::path::PathBuf::from("/src/app");

    let first = session.follow_worktrees(&app).unwrap();
    assert_eq!(first.worktrees.len(), 1);
    assert!(!session.client().unwrap().is_closed());

    streams.lock().unwrap().clear();
    assert_eq!(notices.recv_timeout(WAIT), Ok(Notice::Disconnected));

    let second = session.follow_worktrees(&app).unwrap();
    assert_eq!(second.worktrees.len(), 1);
    let added = Listing {
        worktrees: vec![worktree("w1", "main"), worktree("w2", "feat")],
        user: None,
    };
    streams.lock().unwrap()[0]
        .try_send(Ok(added.clone().into()))
        .unwrap();
    match notices.recv_timeout(WAIT) {
        Ok(Notice::Worktrees(followed)) => {
            assert_eq!(followed.project, app);
            assert_eq!(followed.listing, added);
        }
        other => panic!("expected updated worktrees after re-follow, got {other:?}"),
    }
}

type WorktreeStreamSender = mpsc::Sender<Result<pb::FollowWorktreesResponse, Status>>;

/// The stand-in: the host's projects listed and followed, the second state as another client
/// adds one, and worktree follows held open until the test drops their senders.
#[derive(Clone, Default)]
struct StandIn {
    worktree_streams: Arc<Mutex<Vec<WorktreeStreamSender>>>,
}

fn listed(names: &[&str]) -> Vec<pb::Project> {
    names.iter().map(|name| project(name).into()).collect()
}

fn lacks<T>() -> Result<T, Status> {
    Err(Status::unimplemented("the stand-in lacks it"))
}

/// The stand-in as the service: its own calls, and those it lacks, each of `request` answering
/// `response`.
macro_rules! stand_in {
    (lacks { $($method:ident($request:ident) -> $response:ident;)* } $($own:item)*) => {
        #[tonic::async_trait]
        impl WorkspaceService for StandIn {
            $($own)*
            $(
                async fn $method(
                    &self,
                    _: Request<pb::$request>,
                ) -> Result<Response<pb::$response>, Status> {
                    lacks()
                }
            )*
        }
    };
}

stand_in! {
    lacks {
        add_project(AddProjectRequest) -> AddProjectResponse;
        remove_project(RemoveProjectRequest) -> RemoveProjectResponse;
        list_worktrees(ListWorktreesRequest) -> ListWorktreesResponse;
        list_branches(ListBranchesRequest) -> ListBranchesResponse;
        create_worktree(CreateWorktreeRequest) -> CreateWorktreeResponse;
        inspect_worktree(InspectWorktreeRequest) -> InspectWorktreeResponse;
        remove_worktree(RemoveWorktreeRequest) -> RemoveWorktreeResponse;
        list_worktree_copies(ListWorktreeCopiesRequest) -> ListWorktreeCopiesResponse;
        create_worktree_from(CreateWorktreeFromRequest) -> CreateWorktreeFromResponse;
        send_project(SendProjectRequest) -> SendProjectResponse;
        list_offered_files(ListOfferedFilesRequest) -> ListOfferedFilesResponse;
        restart_container(RestartContainerRequest) -> RestartContainerResponse;
        try_container_again(TryContainerAgainRequest) -> TryContainerAgainResponse;
        set_up_environment(SetUpEnvironmentRequest) -> SetUpEnvironmentResponse;
        save_environment(SaveEnvironmentRequest) -> SaveEnvironmentResponse;
        take_branch(TakeBranchRequest) -> TakeBranchResponse;
        get_host_facts(GetHostFactsRequest) -> GetHostFactsResponse;
        prepare_cloud(PrepareCloudRequest) -> PrepareCloudResponse;
        set_worktrees_dir(SetWorktreesDirRequest) -> SetWorktreesDirResponse;
        ask_move(AskMoveRequest) -> AskMoveResponse;
        start_move(StartMoveRequest) -> StartMoveResponse;
        cancel_move(CancelMoveRequest) -> CancelMoveResponse;
        discard_parked_changes(DiscardParkedChangesRequest) -> DiscardParkedChangesResponse;
        remove_parked(RemoveParkedRequest) -> RemoveParkedResponse;
        check_move(CheckMoveRequest) -> CheckMoveResponse;
        receive_move(ReceiveMoveRequest) -> ReceiveMoveResponse;
        turn_over(TurnOverRequest) -> TurnOverResponse;
        settle_move(SettleMoveRequest) -> SettleMoveResponse;
    }

    type FollowProjectsStream = Answers<pb::FollowProjectsResponse>;
    type FollowWorktreesStream = Answers<pb::FollowWorktreesResponse>;
    type FollowEnvironmentStream = Answers<pb::FollowEnvironmentResponse>;
    type FollowCheckoutStream = Answers<pb::FollowCheckoutResponse>;
    type FollowCloudStream = Answers<pb::FollowCloudResponse>;
    type FollowReceptionStream = Answers<pb::FollowReceptionResponse>;
    type PackStream = Answers<pb::PackResponse>;
    type JoinStream = Answers<pb::JoinResponse>;

    async fn list_projects(
        &self,
        _: Request<pb::ListProjectsRequest>,
    ) -> Result<Response<pb::ListProjectsResponse>, Status> {
        Ok(Response::new(pb::ListProjectsResponse {
            projects: listed(&["app"]),
        }))
    }

    async fn follow_projects(
        &self,
        _: Request<pb::FollowProjectsRequest>,
    ) -> Result<Response<Self::FollowProjectsStream>, Status> {
        let states = [listed(&["app"]), listed(&["app", "site"])]
            .map(|projects| Ok(pb::FollowProjectsResponse { projects }));
        let states = tokio_stream::iter(states).chain(tokio_stream::pending());
        Ok(Response::new(Box::pin(states)))
    }

    async fn follow_worktrees(
        &self,
        _: Request<pb::FollowWorktreesRequest>,
    ) -> Result<Response<Self::FollowWorktreesStream>, Status> {
        let (tx, rx) = mpsc::channel(8);
        let initial = Listing {
            worktrees: vec![worktree("w1", "main")],
            user: None,
        };
        tx.try_send(Ok(initial.into())).unwrap();
        self.worktree_streams.lock().unwrap().push(tx);
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn follow_environment(
        &self,
        _: Request<pb::FollowEnvironmentRequest>,
    ) -> Result<Response<Self::FollowEnvironmentStream>, Status> {
        lacks()
    }

    async fn follow_checkout(
        &self,
        _: Request<pb::FollowCheckoutRequest>,
    ) -> Result<Response<Self::FollowCheckoutStream>, Status> {
        lacks()
    }

    async fn follow_cloud(
        &self,
        _: Request<pb::FollowCloudRequest>,
    ) -> Result<Response<Self::FollowCloudStream>, Status> {
        lacks()
    }

    async fn follow_reception(
        &self,
        _: Request<pb::FollowReceptionRequest>,
    ) -> Result<Response<Self::FollowReceptionStream>, Status> {
        lacks()
    }

    async fn pack(
        &self,
        _: Request<Streaming<pb::PackRequest>>,
    ) -> Result<Response<Self::PackStream>, Status> {
        lacks()
    }

    async fn join(
        &self,
        _: Request<Streaming<pb::JoinRequest>>,
    ) -> Result<Response<Self::JoinStream>, Status> {
        lacks()
    }
}
