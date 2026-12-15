//! What the client follows: the host's chats as lists show them (`FollowThreads`), and each chat
//! open (`OpenThread`). Each is a stream of its own, whose first message says how what it
//! follows is now, and which hands each change after on, on the runtime, until the caller lets
//! go of the [`Following`], the host ends it, or the connection does.

use koyo_proto::chat::v1 as pb;
use koyo_rpc::call::Invalid;
use tonic::Streaming;

use super::{Client, ClientError, within};
use crate::cli::CliChatSummary;
use crate::events::Event;
use crate::ids::ThreadId;
use crate::methods::{OpenParams, ThreadSnapshot};
use crate::model::ThreadSummary;

/// A follow under way: dropping it lets go, and the host stops sending its changes.
#[derive(Debug)]
pub struct Following {
    hearing: tokio::task::AbortHandle,
}

impl Drop for Following {
    fn drop(&mut self) {
        self.hearing.abort();
    }
}

/// The host's chats now, as a follow of them first says them.
#[derive(Clone, Debug, PartialEq)]
pub struct Followed {
    /// Its chats, not subagents', as lists show them.
    pub summaries: Vec<ThreadSummary>,
    /// The chats in a provider's own CLI it has heard from.
    pub cli_chats: Vec<CliChatSummary>,
    /// The folders whose chats a move holds.
    pub held: Vec<String>,
}

impl Client {
    /// The host's chats now, and each change after handed to `deliver`, until it takes no more.
    pub fn follow_threads(
        &self,
        deliver: impl FnMut(Event) -> bool + Send + 'static,
    ) -> Result<(Followed, Following), ClientError> {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpcs = self.rpcs.clone();
        let request = self.request(pb::FollowThreadsRequest {}, None);
        let opened = runtime.block_on(within(async move {
            let mut stream = rpcs.chat.follow_threads(request).await?.into_inner();
            let first = stream.message().await?;
            Ok::<_, tonic::Status>((first, stream))
        }))?;
        let (first, stream) = opened.map_err(|status| ClientError::of(&status, &self.release))?;
        let now = match first.and_then(|first| first.kind) {
            Some(pb::follow_threads_response::Kind::Threads(threads)) => {
                Followed::try_from(threads)?
            }
            _ => {
                return Err(Invalid("the chats followed came without the chats now".into()).into());
            }
        };
        let read = |message: pb::FollowThreadsResponse| match message.kind {
            Some(pb::follow_threads_response::Kind::Event(event)) => {
                Event::try_from(event).map(Some)
            }
            _ => Ok(None),
        };
        let hearing = runtime.spawn(hear(stream, read, deliver)).abort_handle();
        Ok((now, Following { hearing }))
    }

    /// The chat `params` names, as it is now, and each change after handed to `deliver`, until
    /// it takes no more.
    pub fn open_thread(
        &self,
        params: &OpenParams,
        deliver: impl FnMut(Event) -> bool + Send + 'static,
    ) -> Result<(ThreadSnapshot, Following), ClientError> {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpcs = self.rpcs.clone();
        let request = self.request(pb::OpenThreadRequest::from(params.clone()), None);
        let opened = runtime.block_on(within(async move {
            let mut stream = rpcs.chat.open_thread(request).await?.into_inner();
            let first = stream.message().await?;
            Ok::<_, tonic::Status>((first, stream))
        }))?;
        let (first, stream) = opened.map_err(|status| ClientError::of(&status, &self.release))?;
        let snapshot = match first.and_then(|first| first.kind) {
            Some(pb::open_thread_response::Kind::Snapshot(snapshot)) => {
                ThreadSnapshot::try_from(snapshot)?
            }
            _ => return Err(Invalid("the chat opened came without itself".into()).into()),
        };
        let thread = params.thread_id.clone();
        let read = move |message: pb::OpenThreadResponse| change_of(&thread, message);
        let hearing = runtime.spawn(hear(stream, read, deliver)).abort_handle();
        Ok((snapshot, Following { hearing }))
    }
}

/// What a message of the chat `thread`'s stream says changed of it.
fn change_of(thread: &ThreadId, message: pb::OpenThreadResponse) -> Result<Option<Event>, Invalid> {
    crate::convert::events::thread_event(thread, message)
}

/// Hands each change `stream` sends, as `read` reads it, to `deliver` until it ends or `deliver`
/// takes no more. A message that says no change of this client's is passed over.
async fn hear<P, R>(mut stream: Streaming<P>, read: R, mut deliver: impl FnMut(Event) -> bool)
where
    R: Fn(P) -> Result<Option<Event>, Invalid>,
{
    while let Ok(Some(message)) = stream.message().await {
        match read(message) {
            Ok(Some(event)) => {
                if !deliver(event) {
                    return;
                }
            }
            Ok(None) => {}
            Err(invalid) => log::warn!("dropping a change this client can't read: {invalid}"),
        }
    }
}
