//! Each follow as a stream of its own: its follower is made before the service follows anything
//! for it, so letting the stream go ends the follow however far it got (`Follows::forget`); the
//! stream says the state as it is now first, when the follow has one at once, then each state the
//! follower is sent, until the service lets the follower go or the client lets the stream go.

use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use koyo_proto::workspace::v1 as pb;
use koyo_workspace_control::convert::{path, worktree_of};
use koyo_workspace_control::{CheckoutNow, Cloud, Environment, Listing, MoveId, Projects, Reception};
use tokio::sync::mpsc;
use tokio_stream::Stream;
use tonic::Status;

use super::blocking;
use crate::follow::Follower;
use crate::service::Service;

/// A follow's stream: its states, each as the wire's `P`.
pub struct Following<T, P> {
    first: Option<T>,
    states: mpsc::Receiver<T>,
    service: Arc<Service>,
    id: u64,
    wire: PhantomData<fn() -> P>,
}

impl<T: Unpin, P: From<T>> Stream for Following<T, P> {
    type Item = Result<P, Status>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let following = self.get_mut();
        if let Some(first) = following.first.take() {
            return Poll::Ready(Some(Ok(first.into())));
        }
        following
            .states
            .poll_recv(cx)
            .map(|state| state.map(|state| Ok(state.into())))
    }
}

impl<T, P> Drop for Following<T, P> {
    fn drop(&mut self) {
        self.service.follows.forget(self.id);
    }
}

/// A follower of `service`'s, and the stream of what it's sent.
fn open<T, P>(service: &Arc<Service>) -> (Follower<T>, Following<T, P>) {
    let (follower, states) = service.follows.follower();
    let id = follower.id;
    let following = Following {
        first: None,
        states,
        service: Arc::clone(service),
        id,
        wire: PhantomData,
    };
    (follower, following)
}

/// The host's projects followed.
pub async fn projects(
    service: &Arc<Service>,
) -> Result<Following<Projects, pb::FollowProjectsResponse>, Status> {
    let (follower, mut following) = open(service);
    let serving = Arc::clone(service);
    following.first = Some(blocking(move || Ok(serving.follow_projects(follower))).await?);
    Ok(following)
}

/// A project's worktrees followed.
pub async fn worktrees(
    service: &Arc<Service>,
    request: pb::FollowWorktreesRequest,
) -> Result<Following<Listing, pb::FollowWorktreesResponse>, Status> {
    let project = path(request.project);
    let (follower, mut following) = open(service);
    let serving = Arc::clone(service);
    let listing = blocking(move || {
        serving.listed(&project)?;
        serving.follows.follow(&serving, &project, follower)
    })
    .await?;
    following.first = Some(listing);
    Ok(following)
}

/// Cloud on the host followed.
pub async fn cloud(
    service: &Arc<Service>,
) -> Result<Following<Cloud, pb::FollowCloudResponse>, Status> {
    let (follower, mut following) = open(service);
    let serving = Arc::clone(service);
    following.first = Some(blocking(move || Ok(serving.follow_cloud(follower))).await?);
    Ok(following)
}

/// A worktree's environment followed: its first state comes as soon as it's read.
pub async fn environment(
    service: &Arc<Service>,
    request: pb::FollowEnvironmentRequest,
) -> Result<Following<Environment, pb::FollowEnvironmentResponse>, Status> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    let (follower, following) = open(service);
    let serving = Arc::clone(service);
    blocking(move || serving.follow_environment(&project, &worktree, follower)).await?;
    Ok(following)
}

/// A worktree's checkout followed: its first state comes as soon as its changes are read.
pub async fn checkout(
    service: &Arc<Service>,
    request: pb::FollowCheckoutRequest,
) -> Result<Following<CheckoutNow, pb::FollowCheckoutResponse>, Status> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    let (follower, following) = open(service);
    let serving = Arc::clone(service);
    blocking(move || serving.follow_checkout(&project, &worktree, follower)).await?;
    Ok(following)
}

/// How a move to the host is received, followed by its source until receiving it ends.
pub async fn reception(
    service: &Arc<Service>,
    request: pb::FollowReceptionRequest,
) -> Result<Following<Reception, pb::FollowReceptionResponse>, Status> {
    let id = MoveId(request.move_id);
    let (follower, mut following) = open(service);
    let serving = Arc::clone(service);
    following.first = Some(blocking(move || Ok(serving.follow_reception(&id, follower))).await?);
    Ok(following)
}
