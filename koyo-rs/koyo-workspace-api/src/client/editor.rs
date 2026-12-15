//! The client's calls about a worktree's Editor: following where it stands, asking it to show a
//! file or what changed, and a browser's connection to its server, its bytes both ways.

use std::path::Path;
use std::time::Duration;

use crossbeam_channel::Receiver;
use koyo_proto::workspace::v1 as pb;
use tokio_stream::StreamExt as _;

use super::follow::{Following, received};
use super::pipe::{Incoming, Outgoing, outgoing};
use super::{Client, ClientError, within};
use crate::convert::text;
use crate::editor::{EditorShow, EditorState};
use crate::model::WorktreeId;

/// How long a show may take: the host checks the file is there first.
const SHOW_TIMEOUT: Duration = Duration::from_secs(10);

impl Client {
    /// Where the Editor of the worktree `worktree` of `project` stands now, then at each change,
    /// its server running while anyone follows it: the follow is what keeps it running.
    pub fn follow_editor(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(Receiver<EditorState>, Following), ClientError> {
        received(|deliver| self.editor_to(project, worktree, deliver))
    }

    /// Follows the Editor of the worktree `worktree` of `project`, each state handed to
    /// `deliver` on gRPC's runtime until it takes no more, or the follow ends with the
    /// connection, when `deliver` is let go of; its server runs while anyone follows it.
    pub fn editor_to(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        deliver: impl FnMut(EditorState) -> bool + Send + 'static,
    ) -> Result<Following, ClientError> {
        let request = pb::FollowEditorRequest {
            project: text(project),
            worktree: worktree.0.clone(),
        };
        self.follow_on(
            self.editor.clone(),
            request,
            |mut rpc, request| async move { rpc.follow_editor(request).await },
            EditorState::try_from,
            deliver,
        )
    }

    /// Shows `show` in each workbench of the Editor of the worktree `worktree` of `project`, or
    /// keeps it for the first that loads.
    pub fn show_in_editor(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        show: EditorShow,
    ) -> Result<(), ClientError> {
        let request = pb::ShowInEditorRequest {
            project: text(project),
            worktree: worktree.0.clone(),
            show: Some(show.into()),
        };
        self.call_on(
            self.editor.clone(),
            (request, SHOW_TIMEOUT),
            |mut rpc, request| async move { rpc.show_in_editor(request).await },
        )?;
        Ok(())
    }

    /// Opens a browser's connection to the server of the worktree `worktree`'s Editor: what the
    /// server sends, and where what the browser sends goes.
    pub fn connect_editor(&self, worktree: &WorktreeId) -> Result<(Incoming, Outgoing), ClientError> {
        let first = pb::ConnectEditorRequest {
            kind: Some(pb::connect_editor_request::Kind::Worktree(worktree.0.clone())),
        };
        let (outgoing, written) = outgoing();
        let requests = tokio_stream::once(first).chain(written.map(|data| {
            pb::ConnectEditorRequest {
                kind: Some(pb::connect_editor_request::Kind::Data(data)),
            }
        }));
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpc = self.editor.clone();
        let answered = runtime.block_on(within(rpc.connect_editor(requests)))?;
        let answers = answered
            .map_err(|status| ClientError::of(&status, &self.release))?
            .into_inner();
        let data = answers.map(|answer| answer.map(|answer| answer.data));
        Ok((self.incoming(data), outgoing))
    }
}
