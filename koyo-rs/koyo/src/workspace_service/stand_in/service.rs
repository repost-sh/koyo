//! The stand-in as `koyo.workspace.v1.WorkspaceService`: each call it takes read into the values
//! the client asked it with, remembered, and answered as the test says, where an answer may wait
//! on the test; each follow's first state its answer, then what the test tells. A call it doesn't
//! take is refused, as not for this stand-in.

use std::sync::Arc;

use futures::channel::mpsc;
use koyo_proto::workspace::v1 as pb;
use koyo_proto::workspace::v1::workspace_service_server::WorkspaceService;
use koyo_rpc::call::{Invalid, required};
use koyo_workspace_control::convert::{self, device, path, refusal, worktree_of};
use koyo_workspace_control::{
    Code, Failure, Loss, Prefix, Projects, Signature, Start, WorktreeId,
};
use tonic::{Request, Response, Status, Streaming};

use super::State;
use super::answers::{Answer, Answers, Call};

/// What the stand-in sends on a follow, as the test tells it.
pub(super) type Sender<T> = mpsc::UnboundedSender<Result<T, Status>>;
pub(super) type Stream<T> = mpsc::UnboundedReceiver<Result<T, Status>>;

type Answered<T> = Result<Response<T>, Status>;

/// The stand-in over `state`, as each connection is served.
pub(super) struct Served(pub(super) Arc<State>);

impl Served {
    /// Remembers `call`, and answers it as `ask` finds the test's answer, written as `wire` says:
    /// where waiting is fine, as a test's answer may wait on the test.
    async fn answer<T, P>(
        &self,
        call: Call,
        ask: impl FnOnce(&Answers) -> Option<Answer<T>> + Send + 'static,
        wire: impl FnOnce(T) -> P,
    ) -> Answered<P>
    where
        T: Send + 'static,
    {
        self.0.asked.lock().unwrap().push(call.clone());
        let state = Arc::clone(&self.0);
        let asked = tokio::task::spawn_blocking(move || {
            ask(&state.answers).unwrap_or_else(|| Err(not_for_this(&call)))
        });
        let answered = asked.await.map_err(|error| Status::internal(error.to_string()))?;
        answered.map(|answer| Response::new(wire(answer))).map_err(|failure| refusal(&failure))
    }
}

/// Why a call the test gave no answer for is refused.
fn not_for_this(call: &Call) -> Failure {
    Failure::new(Code::Invalid, format!("not for this stand-in: {call:?}"))
}

/// What a call's message says, which must read: refused as the service refuses one that
/// doesn't.
fn read<T>(read: Result<T, Invalid>) -> Result<T, Status> {
    read.map_err(|invalid| refusal(&invalid.into()))
}

/// A follow's stream, its first state `first`, and what's sent on it after.
pub(super) fn opened<T>(first: Option<T>) -> (Sender<T>, Stream<T>) {
    let (sender, stream) = mpsc::unbounded();
    if let Some(first) = first {
        let _ = sender.unbounded_send(Ok(first));
    }
    (sender, stream)
}

/// The stand-in as the service: those calls it never takes, each of `request` answering
/// `response`, refused.
macro_rules! served {
    (refuses { $($method:ident($request:ident) -> $response:ident;)* } $($own:item)*) => {
        #[tonic::async_trait]
        impl WorkspaceService for Served {
            $($own)*
            $(
                async fn $method(&self, _: Request<pb::$request>) -> Answered<pb::$response> {
                    let why = format!("not for this stand-in: {}", stringify!($method));
                    Err(refusal(&Failure::new(Code::Invalid, why)))
                }
            )*
        }
    };
}

served! {
    refuses {
        create_worktree(CreateWorktreeRequest) -> CreateWorktreeResponse;
        send_project(SendProjectRequest) -> SendProjectResponse;
        take_branch(TakeBranchRequest) -> TakeBranchResponse;
        set_worktrees_dir(SetWorktreesDirRequest) -> SetWorktreesDirResponse;
        remove_parked(RemoveParkedRequest) -> RemoveParkedResponse;
        check_move(CheckMoveRequest) -> CheckMoveResponse;
        receive_move(ReceiveMoveRequest) -> ReceiveMoveResponse;
        turn_over(TurnOverRequest) -> TurnOverResponse;
        settle_move(SettleMoveRequest) -> SettleMoveResponse;
    }

    type FollowProjectsStream = Stream<pb::FollowProjectsResponse>;
    type FollowWorktreesStream = Stream<pb::FollowWorktreesResponse>;
    type FollowEnvironmentStream = Stream<pb::FollowEnvironmentResponse>;
    type FollowCheckoutStream = Stream<pb::FollowCheckoutResponse>;
    type FollowCloudStream = Stream<pb::FollowCloudResponse>;
    type FollowReceptionStream = Stream<pb::FollowReceptionResponse>;
    type PackStream = Stream<pb::PackResponse>;
    type JoinStream = Stream<pb::JoinResponse>;

    async fn list_projects(&self, _: Request<pb::ListProjectsRequest>) -> Answered<pb::ListProjectsResponse> {
        let ask = |answers: &Answers| answers.projects.as_ref().map(|answer| answer());
        self.answer(Call::ListProjects, ask, |projects| Projects { projects }.into()).await
    }

    async fn follow_projects(
        &self,
        _: Request<pb::FollowProjectsRequest>,
    ) -> Answered<Self::FollowProjectsStream> {
        let ask = |answers: &Answers| answers.projects.as_ref().map(|answer| answer());
        let first = |projects| pb::FollowProjectsResponse::from(Projects { projects });
        let first = self.answer(Call::FollowProjects, ask, first).await?.into_inner();
        let (sender, stream) = opened(Some(first));
        self.0.followers.lock().unwrap().projects.push(sender);
        Ok(Response::new(stream))
    }

    async fn add_project(&self, request: Request<pb::AddProjectRequest>) -> Answered<pb::AddProjectResponse> {
        let added = path(request.into_inner().path);
        let call = Call::AddProject { path: added.clone() };
        let ask = move |answers: &Answers| answers.add_project.as_ref().map(|answer| answer(&added));
        self.answer(call, ask, Into::into).await
    }

    async fn remove_project(
        &self,
        request: Request<pb::RemoveProjectRequest>,
    ) -> Answered<pb::RemoveProjectResponse> {
        let project = path(request.into_inner().project);
        let call = Call::RemoveProject { project: project.clone() };
        let ask = move |answers: &Answers| answers.remove_project.as_ref().map(|answer| answer(&project));
        self.answer(call, ask, |()| pb::RemoveProjectResponse {}).await
    }

    async fn list_worktrees(
        &self,
        request: Request<pb::ListWorktreesRequest>,
    ) -> Answered<pb::ListWorktreesResponse> {
        let project = path(request.into_inner().project);
        let call = Call::ListWorktrees { project: project.clone() };
        let ask = move |answers: &Answers| answers.worktrees.as_ref().map(|answer| answer(&project));
        self.answer(call, ask, Into::into).await
    }

    async fn follow_worktrees(
        &self,
        request: Request<pb::FollowWorktreesRequest>,
    ) -> Answered<Self::FollowWorktreesStream> {
        let project = path(request.into_inner().project);
        let call = Call::FollowWorktrees { project: project.clone() };
        let asked = project.clone();
        let ask = move |answers: &Answers| answers.worktrees.as_ref().map(|answer| answer(&asked));
        let first = self.answer(call, ask, pb::FollowWorktreesResponse::from).await?.into_inner();
        let (sender, stream) = opened(Some(first));
        self.0.followers.lock().unwrap().worktrees.push((project, sender));
        Ok(Response::new(stream))
    }

    async fn list_branches(
        &self,
        request: Request<pb::ListBranchesRequest>,
    ) -> Answered<pb::ListBranchesResponse> {
        let request = request.into_inner();
        let prefix: Prefix = read(required(request.prefix, "the prefix").and_then(TryInto::try_into))?;
        let project = path(request.project);
        let call = Call::ListBranches { project: project.clone(), prefix: prefix.clone() };
        let ask = move |answers: &Answers| answers.branches.as_ref().map(|answer| answer(&project, &prefix));
        self.answer(call, ask, Into::into).await
    }

    async fn inspect_worktree(
        &self,
        request: Request<pb::InspectWorktreeRequest>,
    ) -> Answered<pb::InspectWorktreeResponse> {
        let request = request.into_inner();
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::InspectWorktree { project: project.clone(), worktree: worktree.clone() };
        let ask = move |answers: &Answers| {
            answers.inspect_worktree.as_ref().map(|answer| answer((&project, &worktree)))
        };
        self.answer(call, ask, Into::into).await
    }

    async fn remove_worktree(
        &self,
        request: Request<pb::RemoveWorktreeRequest>,
    ) -> Answered<pb::RemoveWorktreeResponse> {
        let request = request.into_inner();
        let loss: Loss = read(required(request.loss, "what it would lose").and_then(TryInto::try_into))?;
        let delete_branch = request.delete_branch;
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::RemoveWorktree {
            project: project.clone(),
            worktree: worktree.clone(),
            loss: loss.clone(),
            delete_branch,
        };
        let ask = move |answers: &Answers| {
            (answers.remove_worktree.as_ref()).map(|answer| answer((&project, &worktree), &loss, delete_branch))
        };
        self.answer(call, ask, Into::into).await
    }

    async fn list_worktree_copies(
        &self,
        request: Request<pb::ListWorktreeCopiesRequest>,
    ) -> Answered<pb::ListWorktreeCopiesResponse> {
        let request = request.into_inner();
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::WorktreeCopies { project: project.clone(), worktree: worktree.clone() };
        let ask = move |answers: &Answers| {
            answers.worktree_copies.as_ref().map(|answer| answer((&project, &worktree)))
        };
        self.answer(call, ask, Into::into).await
    }

    async fn create_worktree_from(
        &self,
        request: Request<pb::CreateWorktreeFromRequest>,
    ) -> Answered<pb::CreateWorktreeFromResponse> {
        let request = request.into_inner();
        let key = read(convert::key(request.key))?;
        let start: Start = read(required(request.start, "what it starts from").and_then(TryInto::try_into))?;
        let from = read(device(&request.from))?;
        let name = request.name;
        let call = Call::CreateWorktreeFrom {
            key: key.clone(),
            name: name.clone(),
            start: start.clone(),
            from,
            files: request.files,
        };
        let ask = move |answers: &Answers| {
            (answers.create_worktree_from.as_ref()).map(|answer| answer(&key, &name, &start, from))
        };
        self.answer(call, ask, Into::into).await
    }

    async fn list_offered_files(
        &self,
        request: Request<pb::ListOfferedFilesRequest>,
    ) -> Answered<pb::ListOfferedFilesResponse> {
        let project = path(request.into_inner().project);
        let call = Call::OfferedFiles { project: project.clone() };
        let ask = move |answers: &Answers| answers.offered_files.as_ref().map(|answer| answer(&project));
        self.answer(call, ask, Into::into).await
    }

    async fn restart_container(
        &self,
        request: Request<pb::RestartContainerRequest>,
    ) -> Answered<pb::RestartContainerResponse> {
        let request = request.into_inner();
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::RestartContainer { project: project.clone(), worktree: worktree.clone() };
        let ask = move |answers: &Answers| {
            answers.restart_container.as_ref().map(|answer| answer((&project, &worktree)))
        };
        self.answer(call, ask, |()| pb::RestartContainerResponse {}).await
    }

    async fn try_container_again(
        &self,
        request: Request<pb::TryContainerAgainRequest>,
    ) -> Answered<pb::TryContainerAgainResponse> {
        let request = request.into_inner();
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::TryContainerAgain { project: project.clone(), worktree: worktree.clone() };
        let ask = move |answers: &Answers| {
            answers.try_container_again.as_ref().map(|answer| answer((&project, &worktree)))
        };
        self.answer(call, ask, |()| pb::TryContainerAgainResponse {}).await
    }

    async fn set_up_environment(
        &self,
        request: Request<pb::SetUpEnvironmentRequest>,
    ) -> Answered<pb::SetUpEnvironmentResponse> {
        let request = request.into_inner();
        let key = read(convert::key(request.key))?;
        let base: koyo_workspace_control::Ref = read(required(request.base, "the base"))?.into();
        let from = read(device(&request.from))?;
        let call = Call::SetUpEnvironment {
            key: key.clone(),
            base: base.clone(),
            from,
            files: request.files,
        };
        let ask = move |answers: &Answers| {
            answers.set_up_environment.as_ref().map(|answer| answer(&key, &base, from))
        };
        self.answer(call, ask, Into::into).await
    }

    async fn follow_environment(
        &self,
        request: Request<pb::FollowEnvironmentRequest>,
    ) -> Answered<Self::FollowEnvironmentStream> {
        let request = request.into_inner();
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::FollowEnvironment { project: project.clone(), worktree: worktree.clone() };
        let asked = (project.clone(), worktree.clone());
        let ask = move |answers: &Answers| {
            (answers.follow_environment.as_ref()).map(|answer| answer((&asked.0, &asked.1)))
        };
        self.answer(call, ask, |()| ()).await?;
        let (sender, stream) = opened(None);
        self.0.followers.lock().unwrap().environments.push(((project, worktree), sender));
        Ok(Response::new(stream))
    }

    async fn follow_checkout(
        &self,
        _: Request<pb::FollowCheckoutRequest>,
    ) -> Answered<Self::FollowCheckoutStream> {
        Err(refusal(&Failure::new(Code::Invalid, "the stand-in has no checkouts")))
    }

    async fn save_environment(
        &self,
        request: Request<pb::SaveEnvironmentRequest>,
    ) -> Answered<pb::SaveEnvironmentResponse> {
        let request = request.into_inner();
        let by: Signature = read(required(request.by, "whom the commit is by").and_then(TryInto::try_into))?;
        let to = read(device(&request.to))?;
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::SaveEnvironment {
            project: project.clone(),
            worktree: worktree.clone(),
            to,
            by: by.clone(),
        };
        let ask = move |answers: &Answers| {
            (answers.save_environment.as_ref()).map(|answer| answer((&project, &worktree), to, &by))
        };
        self.answer(call, ask, |()| pb::SaveEnvironmentResponse {}).await
    }

    async fn get_host_facts(&self, _: Request<pb::GetHostFactsRequest>) -> Answered<pb::GetHostFactsResponse> {
        let ask = |answers: &Answers| answers.facts.as_ref().map(|answer| answer());
        self.answer(Call::HostFacts, ask, Into::into).await
    }

    async fn follow_cloud(&self, _: Request<pb::FollowCloudRequest>) -> Answered<Self::FollowCloudStream> {
        let ask = |answers: &Answers| answers.cloud.as_ref().map(|answer| answer());
        let first = self.answer(Call::FollowCloud, ask, pb::FollowCloudResponse::from).await?.into_inner();
        let (sender, stream) = opened(Some(first));
        self.0.followers.lock().unwrap().cloud.push(sender);
        Ok(Response::new(stream))
    }

    async fn prepare_cloud(&self, _: Request<pb::PrepareCloudRequest>) -> Answered<pb::PrepareCloudResponse> {
        let ask = |answers: &Answers| answers.prepare_cloud.as_ref().map(|answer| answer());
        self.answer(Call::PrepareCloud, ask, |()| pb::PrepareCloudResponse {}).await
    }

    async fn ask_move(&self, request: Request<pb::AskMoveRequest>) -> Answered<pb::AskMoveResponse> {
        let request = request.into_inner();
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::AskMove { project: project.clone(), worktree: worktree.clone() };
        let ask = move |answers: &Answers| answers.ask_move.as_ref().map(|answer| answer((&project, &worktree)));
        self.answer(call, ask, Into::into).await
    }

    async fn start_move(&self, request: Request<pb::StartMoveRequest>) -> Answered<pb::StartMoveResponse> {
        let request = request.into_inner();
        let to = read(device(&request.to))?;
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::StartMove {
            project: project.clone(),
            worktree: worktree.clone(),
            to,
            files: request.files,
        };
        let ask = move |answers: &Answers| {
            answers.start_move.as_ref().map(|answer| answer((&project, &worktree), to))
        };
        self.answer(call, ask, Into::into).await
    }

    async fn cancel_move(&self, request: Request<pb::CancelMoveRequest>) -> Answered<pb::CancelMoveResponse> {
        let request = request.into_inner();
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::CancelMove { project: project.clone(), worktree: worktree.clone() };
        let ask = move |answers: &Answers| answers.cancel_move.as_ref().map(|answer| answer((&project, &worktree)));
        self.answer(call, ask, |()| pb::CancelMoveResponse {}).await
    }

    async fn discard_parked_changes(
        &self,
        request: Request<pb::DiscardParkedChangesRequest>,
    ) -> Answered<pb::DiscardParkedChangesResponse> {
        let request = request.into_inner();
        let key = read(convert::key(request.key))?;
        let worktree = WorktreeId(request.worktree);
        let call = Call::DiscardParkedChanges { key: key.clone(), worktree: worktree.clone() };
        let ask = move |answers: &Answers| {
            answers.discard_parked_changes.as_ref().map(|answer| answer(&key, &worktree))
        };
        self.answer(call, ask, |()| pb::DiscardParkedChangesResponse {}).await
    }

    async fn follow_reception(
        &self,
        _: Request<pb::FollowReceptionRequest>,
    ) -> Answered<Self::FollowReceptionStream> {
        Err(refusal(&Failure::new(Code::Invalid, "the stand-in carries no moves")))
    }

    async fn pack(&self, _: Request<Streaming<pb::PackRequest>>) -> Answered<Self::PackStream> {
        Err(refusal(&Failure::new(Code::Invalid, "the stand-in carries no moves")))
    }

    async fn join(&self, _: Request<Streaming<pb::JoinRequest>>) -> Answered<Self::JoinStream> {
        Err(refusal(&Failure::new(Code::Invalid, "the stand-in carries no moves")))
    }
}
