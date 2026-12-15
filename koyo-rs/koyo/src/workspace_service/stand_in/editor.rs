//! The stand-in as `koyo.workspace.v1.EditorService`: a follow of a worktree's Editor remembered,
//! its states what the test tells (`StandIn::tell_editor`); a show remembered and taken; and a
//! browser's connection to a workbench's server refused, as not for this stand-in.

use std::sync::Arc;

use koyo_proto::workspace::v1 as pb;
use koyo_proto::workspace::v1::editor_service_server::EditorService;
use koyo_workspace_control::convert::{refusal, worktree_of};
use koyo_workspace_control::{Code, EditorShow, Failure};
use tonic::{Request, Response, Status, Streaming};

use super::State;
use super::answers::Call;
use super::service::{Stream, opened};

/// The stand-in's Editors over `state`, as each connection is served.
pub(super) struct ServedEditor(pub(super) Arc<State>);

#[tonic::async_trait]
impl EditorService for ServedEditor {
    type FollowEditorStream = Stream<pb::FollowEditorResponse>;
    type ConnectEditorStream = Stream<pb::ConnectEditorResponse>;

    async fn follow_editor(
        &self,
        request: Request<pb::FollowEditorRequest>,
    ) -> Result<Response<Self::FollowEditorStream>, Status> {
        let request = request.into_inner();
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::FollowEditor { project, worktree: worktree.clone() };
        self.0.asked.lock().unwrap().push(call);
        let (sender, stream) = opened(None);
        self.0.followers.lock().unwrap().editors.push((worktree, sender));
        Ok(Response::new(stream))
    }

    async fn show_in_editor(
        &self,
        request: Request<pb::ShowInEditorRequest>,
    ) -> Result<Response<pb::ShowInEditorResponse>, Status> {
        let request = request.into_inner();
        let show = EditorShow::try_from(request.show)
            .map_err(|invalid| refusal(&Failure::from(invalid)))?;
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let call = Call::ShowInEditor { project, worktree, show };
        self.0.asked.lock().unwrap().push(call);
        Ok(Response::new(pb::ShowInEditorResponse {}))
    }

    async fn connect_editor(
        &self,
        _request: Request<Streaming<pb::ConnectEditorRequest>>,
    ) -> Result<Response<Self::ConnectEditorStream>, Status> {
        let failure = Failure::new(Code::Invalid, "not for this stand-in: ConnectEditor");
        Err(refusal(&failure))
    }
}
