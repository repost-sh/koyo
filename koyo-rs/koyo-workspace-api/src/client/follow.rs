//! What the client follows: the host's projects, a project's worktrees, Cloud on the host, a
//! worktree's environment, what its checkout has, and how a move to the host is received. Each is a
//! stream of its own, whose states, the first as it is now, are handed to a receiver the caller
//! drains on its threads, until the caller lets go of the [`Following`], the service ends it, or
//! the connection does: then the receiver ends. A session (`crate::session`) has each state
//! handed to it as it comes instead.

use std::future::Future;
use std::path::Path;

use crossbeam_channel::Receiver;
use koyo_proto::workspace::v1 as pb;
use tokio::sync::watch;
use tonic::{Request, Status, Streaming};

use super::{Client, ClientError, Rpc, within};
use crate::checkout::{Checkout, CheckoutNow};
use crate::cloud::Cloud;
use koyo_rpc::call::Invalid;

use crate::convert::text;
use crate::environment::Environment;
use crate::model::{Listing, Project, Projects, WorktreeId};
use crate::moves::{MoveId, Reception};

/// A follow under way: dropping it lets go, and the service stops sending its states.
#[derive(Debug)]
pub struct Following {
    hearing: tokio::task::AbortHandle,
    ended: watch::Receiver<bool>,
}

impl Following {
    /// Whether the stream has already ended on its own, without being let go here.
    pub(crate) fn is_ended(&self) -> bool {
        *self.ended.borrow()
    }

    /// Resolves once the follow ends: `true` if the stream ended on its own (server closed or
    /// errored), `false` if this [`Following`] was dropped or its receiver stopped taking states.
    pub(crate) fn ended(&self) -> impl Future<Output = bool> + Send + 'static {
        let mut ended = self.ended.clone();
        async move { ended.wait_for(|done| *done).await.is_ok() }
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        self.hearing.abort();
    }
}

impl Client {
    /// The host's projects now, then again each time one is added or removed, by any client.
    pub fn follow_projects(&self) -> Result<(Receiver<Vec<Project>>, Following), ClientError> {
        received(|deliver| self.projects_to(deliver))
    }

    /// `project`'s worktrees now, then again each time they change, until the project is
    /// removed.
    pub fn follow_worktrees(
        &self,
        project: &Path,
    ) -> Result<(Receiver<Listing>, Following), ClientError> {
        received(|deliver| self.worktrees_to(project, deliver))
    }

    /// Cloud on the host now, then again each time it changes, as each step of its preparation
    /// does.
    pub fn follow_cloud(&self) -> Result<(Receiver<Cloud>, Following), ClientError> {
        received(|deliver| self.cloud_to(deliver))
    }

    /// The environment the checkout of the worktree `worktree` of `project` has: as soon as it's
    /// read, then again each time it or its save changes.
    pub fn follow_environment(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(Receiver<Environment>, Following), ClientError> {
        received(|deliver| self.environment_to(project, worktree, deliver))
    }

    /// What the checkout of the worktree `worktree` of `project` has changed and how its branch
    /// stands, as soon as that's read, then again each time it changes: none while the host has no
    /// checkout of it among its own files, as of a worktree in a container.
    pub fn follow_checkout(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(Receiver<Option<Checkout>>, Following), ClientError> {
        let request = pb::FollowCheckoutRequest {
            project: text(project),
            worktree: worktree.0.clone(),
        };
        received(|deliver| {
            self.follow(
                request,
                |mut rpc, request| async move { rpc.follow_checkout(request).await },
                |said| CheckoutNow::try_from(said).map(|CheckoutNow(checkout)| checkout),
                deliver,
            )
        })
    }

    /// Of a move to the host: how receiving the move `id` stands now, then again each time the
    /// environment the work needs begins or ends being made there, then how receiving ended, as
    /// the follow ends.
    pub fn follow_reception(
        &self,
        id: &MoveId,
    ) -> Result<(Receiver<Reception>, Following), ClientError> {
        let request = pb::FollowReceptionRequest {
            move_id: id.0.clone(),
        };
        received(|deliver| {
            self.follow(
                request,
                |mut rpc, request| async move { rpc.follow_reception(request).await },
                Reception::try_from,
                deliver,
            )
        })
    }

    /// Follows the host's projects, each state handed to `deliver`.
    pub(crate) fn projects_to(
        &self,
        deliver: impl FnMut(Vec<Project>) -> bool + Send + 'static,
    ) -> Result<Following, ClientError> {
        let read = |listed: pb::FollowProjectsResponse| {
            Projects::try_from(listed).map(|listed| listed.projects)
        };
        self.follow(
            pb::FollowProjectsRequest {},
            |mut rpc, request| async move { rpc.follow_projects(request).await },
            read,
            deliver,
        )
    }

    /// Follows `project`'s worktrees, each state handed to `deliver`.
    pub(crate) fn worktrees_to(
        &self,
        project: &Path,
        deliver: impl FnMut(Listing) -> bool + Send + 'static,
    ) -> Result<Following, ClientError> {
        let request = pb::FollowWorktreesRequest {
            project: text(project),
        };
        self.follow(
            request,
            |mut rpc, request| async move { rpc.follow_worktrees(request).await },
            Listing::try_from,
            deliver,
        )
    }

    /// Follows Cloud on the host, each state handed to `deliver`.
    pub(crate) fn cloud_to(
        &self,
        deliver: impl FnMut(Cloud) -> bool + Send + 'static,
    ) -> Result<Following, ClientError> {
        self.follow(
            pb::FollowCloudRequest {},
            |mut rpc, request| async move { rpc.follow_cloud(request).await },
            Cloud::try_from,
            deliver,
        )
    }

    /// Follows the environment of the worktree `worktree` of `project`, each state handed to
    /// `deliver`.
    pub(crate) fn environment_to(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        deliver: impl FnMut(Environment) -> bool + Send + 'static,
    ) -> Result<Following, ClientError> {
        let request = pb::FollowEnvironmentRequest {
            project: text(project),
            worktree: worktree.0.clone(),
        };
        self.follow(
            request,
            |mut rpc, request| async move { rpc.follow_environment(request).await },
            Environment::try_from,
            deliver,
        )
    }

    /// Opens the follow `call` makes with `message`, which the service must answer within
    /// [`super::REQUEST_TIMEOUT`]: each state it sends, as `read` reads it, handed to `deliver`,
    /// on the runtime, until it says it takes no more.
    fn follow<M, P, T, F>(
        &self,
        message: M,
        call: impl FnOnce(Rpc, Request<M>) -> F,
        read: fn(P) -> Result<T, Invalid>,
        deliver: impl FnMut(T) -> bool + Send + 'static,
    ) -> Result<Following, ClientError>
    where
        F: Future<Output = Result<tonic::Response<Streaming<P>>, Status>>,
        P: Send + 'static,
        T: Send + 'static,
    {
        self.follow_on(self.rpc.clone(), message, call, read, deliver)
    }

    /// Opens the follow `call` of `rpc`'s makes with `message`, as [`Client::follow`] does.
    pub(super) fn follow_on<C, M, P, T, F>(
        &self,
        rpc: C,
        message: M,
        call: impl FnOnce(C, Request<M>) -> F,
        read: fn(P) -> Result<T, Invalid>,
        deliver: impl FnMut(T) -> bool + Send + 'static,
    ) -> Result<Following, ClientError>
    where
        F: Future<Output = Result<tonic::Response<Streaming<P>>, Status>>,
        P: Send + 'static,
        T: Send + 'static,
    {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let answered = runtime.block_on(within(call(rpc, Request::new(message))))?;
        let stream = answered
            .map_err(|status| ClientError::of(&status, &self.release))?
            .into_inner();
        let (ending, ended) = watch::channel(false);
        let hearing = runtime
            .spawn(hear(stream, read, deliver, ending))
            .abort_handle();
        Ok(Following { hearing, ended })
    }
}

/// A follow whose states `open` hands on, received: each on the receiver, which the caller
/// drains on its threads.
pub(super) fn received<T: Send + 'static>(
    open: impl FnOnce(Box<dyn FnMut(T) -> bool + Send>) -> Result<Following, ClientError>,
) -> Result<(Receiver<T>, Following), ClientError> {
    let (states, heard) = crossbeam_channel::unbounded();
    let following = open(Box::new(move |state| states.send(state).is_ok()))?;
    Ok((heard, following))
}

/// Hands each state of `stream`, as `read` reads it, to `deliver` until it ends or `deliver`
/// takes no more. Signals `ending` only when the stream itself ends, not when `deliver` stops or
/// the task is aborted on drop.
async fn hear<P, T>(
    mut stream: Streaming<P>,
    read: fn(P) -> Result<T, Invalid>,
    mut deliver: impl FnMut(T) -> bool,
    ending: watch::Sender<bool>,
) {
    loop {
        match stream.message().await {
            Ok(Some(message)) => match read(message) {
                Ok(state) => {
                    if !deliver(state) {
                        return;
                    }
                }
                Err(invalid) => log::warn!("dropping a state this client can't read: {invalid}"),
            },
            Ok(None) => break,
            Err(status) => {
                log::debug!("workspace follow stream ended: {status}");
                break;
            }
        }
    }
    ending.send_replace(true);
}
