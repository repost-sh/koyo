//! A follow's stream: the follow handed to the UI thread, which answers the slot it puts each
//! state in; the stream sends the state now, then the newest each time another came, until the
//! follow ends, why it ended last.

use std::pin::Pin;

use koyo_app_api::convert::refusal;
use tonic::{Request, Response, Status};

use super::super::Request as Asked;
use super::super::follows::{Asking, Followed, Told};
use super::{Answer, Served};

/// A follow's stream of `M`s.
pub(crate) type Stream<M> = Pin<Box<dyn futures::Stream<Item = Result<M, Status>> + Send>>;

impl Served {
    /// Follows `F` for the session `request` names, as `request` asks.
    pub(super) async fn follow<F: Followed>(
        &self,
        request: Request<F::Request>,
    ) -> Answer<Stream<F::Message>> {
        let caller = self.session(&request)?;
        let asked = F::asked(request.into_inner())?;
        let told = self
            .ask_for(|reply| {
                Asked::Follow(Box::new(Asking::<F> {
                    caller,
                    asked,
                    reply,
                }))
            })
            .await?;
        Ok(Response::new(stream(told)))
    }
}

/// What's put in `told`: what's there now, then the newest each time another was put there,
/// until its follow ends, why it ended last.
fn stream<M: Clone + Send + Sync + 'static>(mut told: Told<M>) -> Stream<M> {
    told.mark_changed();
    Box::pin(futures::stream::unfold(Some(told), |told| async move {
        let mut told = told?;
        told.changed().await.ok()?;
        let state = told.borrow_and_update().clone();
        Some(match state {
            Ok(message) => (Ok(message), Some(told)),
            Err(why) => (Err(refusal(&why)), None),
        })
    }))
}
