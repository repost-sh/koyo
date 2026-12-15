//! The service's Editors as `koyo.workspace.v1.EditorService`: each follow a stream of its own,
//! whose drop lets its follower go; a show checked, then sent or kept; a browser's connection
//! joined to its server (`crate::editor::tunnel`).

use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use koyo_proto::workspace::v1 as pb;
use koyo_proto::workspace::v1::editor_service_server::EditorService;
use koyo_workspace_control::convert::worktree_of;
use koyo_workspace_control::{Code, EditorShow, EditorState, Failure, WorktreeId};
use tokio::sync::mpsc;
use tokio_stream::Stream;
use tonic::{Request, Response, Status, Streaming};

use super::{Answer, Rpc, blocking};
use crate::editor::tunnel::{self, Tunnel};
use crate::follow::FOLLOW_AHEAD;
use crate::service::Service;

/// A follow of a worktree's Editor: where it stands, each change after.
pub struct EditorFollowing {
    states: mpsc::Receiver<EditorState>,
    service: Arc<Service>,
    worktree: WorktreeId,
    id: u64,
}

impl Stream for EditorFollowing {
    type Item = Result<pb::FollowEditorResponse, Status>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        (self.get_mut().states.poll_recv(cx)).map(|state| state.map(|state| Ok(state.into())))
    }
}

impl Drop for EditorFollowing {
    fn drop(&mut self) {
        self.service.unfollow_editor(&self.worktree, self.id);
    }
}

#[tonic::async_trait]
impl EditorService for Rpc {
    type FollowEditorStream = EditorFollowing;
    type ConnectEditorStream = Tunnel;

    async fn follow_editor(
        &self,
        request: Request<pb::FollowEditorRequest>,
    ) -> Answer<Self::FollowEditorStream> {
        let request = request.into_inner();
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let service = Arc::clone(&self.service);
        let (follower, states) = mpsc::channel(FOLLOW_AHEAD);
        let following = blocking(move || {
            let place = service.editor_place(&project, &worktree)?;
            let id = service.follow_editor(&worktree, place, follower);
            Ok(EditorFollowing {
                states,
                service,
                worktree,
                id,
            })
        })
        .await?;
        Ok(Response::new(following))
    }

    async fn show_in_editor(
        &self,
        request: Request<pb::ShowInEditorRequest>,
    ) -> Answer<pb::ShowInEditorResponse> {
        let request = request.into_inner();
        let show = EditorShow::try_from(request.show).map_err(|invalid| {
            koyo_workspace_control::convert::refusal(&Failure::from(invalid))
        })?;
        let (project, worktree) = worktree_of(request.project, request.worktree);
        let service = Arc::clone(&self.service);
        blocking(move || {
            let (place, _) = service.editor_place(&project, &worktree)?;
            if let EditorShow::File { path, .. } = &show {
                service.editor_file(&place, Path::new(path))?;
            }
            service.show_in_editor(&worktree, place, show);
            Ok(pb::ShowInEditorResponse {})
        })
        .await
        .map(Response::new)
    }

    async fn connect_editor(
        &self,
        request: Request<Streaming<pb::ConnectEditorRequest>>,
    ) -> Answer<Self::ConnectEditorStream> {
        let mut sent = request.into_inner();
        let first = sent.message().await?.and_then(|first| first.kind);
        let Some(pb::connect_editor_request::Kind::Worktree(worktree)) = first else {
            return Err(Status::invalid_argument("a connection's first message names its worktree"));
        };
        let worktree = WorktreeId(worktree);
        let service = Arc::clone(&self.service);
        let socket = blocking(move || service.editor_socket(&worktree)).await?;
        tunnel::join(&socket, sent).await.map(Response::new)
    }
}

/// The refusal of a file that isn't there.
pub fn no_file(path: &Path) -> Failure {
    Failure::new(Code::NotFound, format!("No file is at {}.", path.display()))
}
