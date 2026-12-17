//! The service as `koyo.workspace.v1.WorkspaceService`: each call's message read into the
//! service's values (`koyo_workspace_control::convert`), carried out where it may block, as git,
//! Incus and a checkout's files do, and its answer written back, a failure as a status with its
//! `Failure` (`calls`, `cloud`, `moves`); each follow a stream of its own (`follows`); each fetch's
//! two ends joined (`crate::moves::pipe`). Its Editors are `koyo.workspace.v1.EditorService`
//! beside it (`editor`). A call comes on the service's own socket, from this
//! machine's user, or on its forwarded socket, from another device of the pool through the
//! gateway's front door, which names that device in `koyo-caller`: a call there that names no
//! caller is refused.

mod calls;
mod cloud;
mod editor;
mod follows;
mod moves;

use std::io;
use std::sync::Arc;

use koyo_proto::workspace::v1 as pb;
use koyo_proto::workspace::v1::editor_service_server::EditorServiceServer;
use koyo_proto::workspace::v1::workspace_service_server::{
    WorkspaceService, WorkspaceServiceServer,
};
use koyo_rpc::serve::Server;
use koyo_rpc::{Caller, Origin};
use koyo_workspace_control::client::{MAX_ANSWER, MAX_CALL};
use koyo_workspace_control::convert::refusal;
use koyo_workspace_control::{CheckoutNow, Cloud, Environment, Failure, Listing, Projects, Reception};
use tonic::service::Routes;
use tonic::service::interceptor::InterceptedService;
use tonic::{Request, Response, Status, Streaming};

use crate::moves::pipe;
use crate::service::Service;

pub use follows::Following;
pub(crate) use editor::no_file;

type Answer<T> = Result<Response<T>, Status>;

/// The service over `service`.
pub struct Rpc {
    service: Arc<Service>,
}

/// The server of `service` on the process's gRPC runtime, serving now as every daemon's does
/// (`koyo_rpc::serve::Server`). Who calls changes nothing it does, but a call on the forwarded
/// socket must name its caller ([`Caller::forwarded`]).
pub fn server(service: &Arc<Service>) -> io::Result<Server<Origin>> {
    let served = WorkspaceServiceServer::new(Rpc {
        service: Arc::clone(service),
    })
    .max_decoding_message_size(MAX_CALL)
    .max_encoding_message_size(MAX_ANSWER);
    let editors = EditorServiceServer::new(Rpc {
        service: Arc::clone(service),
    })
    .max_decoding_message_size(MAX_CALL)
    .max_encoding_message_size(MAX_ANSWER);
    let here = Routes::new(served.clone()).add_service(editors.clone());
    let forwarded = Routes::new(InterceptedService::new(served, named))
        .add_service(InterceptedService::new(editors, named));
    Server::start(move |origin: &Origin| match origin {
        Origin::Forwarded => forwarded.clone(),
        Origin::Here => here.clone(),
    })
}

/// `request`, which must name its caller, as a call the gateway passed on does.
fn named(request: Request<()>) -> Result<Request<()>, Status> {
    Caller::forwarded(request.metadata())?;
    Ok(request)
}

impl Rpc {
    /// Carries out `work` with `request`'s message where it may block, and answers what it
    /// gives.
    async fn answer<M, T>(
        &self,
        request: Request<M>,
        work: impl FnOnce(&Arc<Service>, M) -> Result<T, Failure> + Send + 'static,
    ) -> Answer<T>
    where
        M: Send + 'static,
        T: Send + 'static,
    {
        let service = Arc::clone(&self.service);
        let message = request.into_inner();
        blocking(move || work(&service, message))
            .await
            .map(Response::new)
    }
}

/// What `work` gives, carried out where it may block: a failure as a status with its `Failure`.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Status> {
    koyo_rpc::call::blocking(work).await?.map_err(|failure| refusal(&failure))
}

#[tonic::async_trait]
impl WorkspaceService for Rpc {
    type FollowProjectsStream = Following<Projects, pb::FollowProjectsResponse>;
    type FollowWorktreesStream = Following<Listing, pb::FollowWorktreesResponse>;
    type FollowEnvironmentStream = Following<Environment, pb::FollowEnvironmentResponse>;
    type FollowCheckoutStream = Following<CheckoutNow, pb::FollowCheckoutResponse>;
    type FollowCloudStream = Following<Cloud, pb::FollowCloudResponse>;
    type FollowReceptionStream = Following<Reception, pb::FollowReceptionResponse>;
    type PackStream = pipe::Packed;
    type JoinStream = pipe::Joined;

    async fn list_projects(
        &self,
        request: Request<pb::ListProjectsRequest>,
    ) -> Answer<pb::ListProjectsResponse> {
        let listed = |service: &Arc<Service>, _| Ok(calls::list_projects(service));
        self.answer(request, listed).await
    }

    async fn follow_projects(
        &self,
        _: Request<pb::FollowProjectsRequest>,
    ) -> Answer<Self::FollowProjectsStream> {
        follows::projects(&self.service).await.map(Response::new)
    }

    async fn add_project(
        &self,
        request: Request<pb::AddProjectRequest>,
    ) -> Answer<pb::AddProjectResponse> {
        self.answer(request, calls::add_project).await
    }

    async fn remove_project(
        &self,
        request: Request<pb::RemoveProjectRequest>,
    ) -> Answer<pb::RemoveProjectResponse> {
        self.answer(request, calls::remove_project).await
    }

    async fn list_worktrees(
        &self,
        request: Request<pb::ListWorktreesRequest>,
    ) -> Answer<pb::ListWorktreesResponse> {
        self.answer(request, calls::list_worktrees).await
    }

    async fn follow_worktrees(
        &self,
        request: Request<pb::FollowWorktreesRequest>,
    ) -> Answer<Self::FollowWorktreesStream> {
        follows::worktrees(&self.service, request.into_inner())
            .await
            .map(Response::new)
    }

    async fn list_branches(
        &self,
        request: Request<pb::ListBranchesRequest>,
    ) -> Answer<pb::ListBranchesResponse> {
        self.answer(request, calls::list_branches).await
    }

    async fn create_worktree(
        &self,
        request: Request<pb::CreateWorktreeRequest>,
    ) -> Answer<pb::CreateWorktreeResponse> {
        self.answer(request, calls::create_worktree).await
    }

    async fn inspect_worktree(
        &self,
        request: Request<pb::InspectWorktreeRequest>,
    ) -> Answer<pb::InspectWorktreeResponse> {
        self.answer(request, calls::inspect_worktree).await
    }

    async fn remove_worktree(
        &self,
        request: Request<pb::RemoveWorktreeRequest>,
    ) -> Answer<pb::RemoveWorktreeResponse> {
        self.answer(request, calls::remove_worktree).await
    }

    async fn list_worktree_copies(
        &self,
        request: Request<pb::ListWorktreeCopiesRequest>,
    ) -> Answer<pb::ListWorktreeCopiesResponse> {
        self.answer(request, moves::list_worktree_copies).await
    }

    async fn create_worktree_from(
        &self,
        request: Request<pb::CreateWorktreeFromRequest>,
    ) -> Answer<pb::CreateWorktreeFromResponse> {
        self.answer(request, moves::create_worktree_from).await
    }

    async fn send_project(
        &self,
        request: Request<pb::SendProjectRequest>,
    ) -> Answer<pb::SendProjectResponse> {
        self.answer(request, moves::send_project).await
    }

    async fn list_offered_files(
        &self,
        request: Request<pb::ListOfferedFilesRequest>,
    ) -> Answer<pb::ListOfferedFilesResponse> {
        self.answer(request, moves::list_offered_files).await
    }

    async fn restart_container(
        &self,
        request: Request<pb::RestartContainerRequest>,
    ) -> Answer<pb::RestartContainerResponse> {
        self.answer(request, cloud::restart_container).await
    }

    async fn try_container_again(
        &self,
        request: Request<pb::TryContainerAgainRequest>,
    ) -> Answer<pb::TryContainerAgainResponse> {
        self.answer(request, cloud::try_container_again).await
    }

    async fn set_up_environment(
        &self,
        request: Request<pb::SetUpEnvironmentRequest>,
    ) -> Answer<pb::SetUpEnvironmentResponse> {
        self.answer(request, cloud::set_up_environment).await
    }

    async fn follow_environment(
        &self,
        request: Request<pb::FollowEnvironmentRequest>,
    ) -> Answer<Self::FollowEnvironmentStream> {
        follows::environment(&self.service, request.into_inner())
            .await
            .map(Response::new)
    }

    async fn follow_checkout(
        &self,
        request: Request<pb::FollowCheckoutRequest>,
    ) -> Answer<Self::FollowCheckoutStream> {
        follows::checkout(&self.service, request.into_inner())
            .await
            .map(Response::new)
    }

    async fn save_environment(
        &self,
        request: Request<pb::SaveEnvironmentRequest>,
    ) -> Answer<pb::SaveEnvironmentResponse> {
        self.answer(request, cloud::save_environment).await
    }

    async fn take_branch(
        &self,
        request: Request<pb::TakeBranchRequest>,
    ) -> Answer<pb::TakeBranchResponse> {
        self.answer(request, cloud::take_branch).await
    }

    async fn get_host_facts(
        &self,
        request: Request<pb::GetHostFactsRequest>,
    ) -> Answer<pb::GetHostFactsResponse> {
        let facts = |service: &Arc<Service>, _| Ok(calls::get_host_facts(service));
        self.answer(request, facts).await
    }

    async fn follow_cloud(
        &self,
        _: Request<pb::FollowCloudRequest>,
    ) -> Answer<Self::FollowCloudStream> {
        follows::cloud(&self.service).await.map(Response::new)
    }

    async fn prepare_cloud(
        &self,
        request: Request<pb::PrepareCloudRequest>,
    ) -> Answer<pb::PrepareCloudResponse> {
        self.answer(request, cloud::prepare_cloud).await
    }

    async fn set_worktrees_dir(
        &self,
        request: Request<pb::SetWorktreesDirRequest>,
    ) -> Answer<pb::SetWorktreesDirResponse> {
        self.answer(request, calls::set_worktrees_dir).await
    }

    async fn ask_move(&self, request: Request<pb::AskMoveRequest>) -> Answer<pb::AskMoveResponse> {
        self.answer(request, moves::ask_move).await
    }

    async fn start_move(
        &self,
        request: Request<pb::StartMoveRequest>,
    ) -> Answer<pb::StartMoveResponse> {
        self.answer(request, moves::start_move).await
    }

    async fn cancel_move(
        &self,
        request: Request<pb::CancelMoveRequest>,
    ) -> Answer<pb::CancelMoveResponse> {
        self.answer(request, moves::cancel_move).await
    }

    async fn discard_parked_changes(
        &self,
        request: Request<pb::DiscardParkedChangesRequest>,
    ) -> Answer<pb::DiscardParkedChangesResponse> {
        self.answer(request, moves::discard_parked_changes).await
    }

    async fn remove_parked(
        &self,
        request: Request<pb::RemoveParkedRequest>,
    ) -> Answer<pb::RemoveParkedResponse> {
        self.answer(request, moves::remove_parked).await
    }

    async fn check_move(
        &self,
        request: Request<pb::CheckMoveRequest>,
    ) -> Answer<pb::CheckMoveResponse> {
        self.answer(request, moves::check_move).await
    }

    async fn receive_move(
        &self,
        request: Request<pb::ReceiveMoveRequest>,
    ) -> Answer<pb::ReceiveMoveResponse> {
        self.answer(request, moves::receive_move).await
    }

    async fn follow_reception(
        &self,
        request: Request<pb::FollowReceptionRequest>,
    ) -> Answer<Self::FollowReceptionStream> {
        follows::reception(&self.service, request.into_inner())
            .await
            .map(Response::new)
    }

    async fn turn_over(
        &self,
        request: Request<pb::TurnOverRequest>,
    ) -> Answer<pb::TurnOverResponse> {
        self.answer(request, moves::turn_over).await
    }

    async fn settle_move(
        &self,
        request: Request<pb::SettleMoveRequest>,
    ) -> Answer<pb::SettleMoveResponse> {
        self.answer(request, moves::settle_move).await
    }

    async fn pack(&self, request: Request<Streaming<pb::PackRequest>>) -> Answer<Self::PackStream> {
        pipe::pack(&self.service, request.into_inner())
            .await
            .map(Response::new)
    }

    async fn join(&self, request: Request<Streaming<pb::JoinRequest>>) -> Answer<Self::JoinStream> {
        pipe::join(&self.service, request.into_inner())
            .await
            .map(Response::new)
    }
}
