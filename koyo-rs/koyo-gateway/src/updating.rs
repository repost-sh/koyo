//! Requests to update (DESIGN 2.2, `PoolService.Update`): a host takes one from any member of
//! its pool and has its [`Updater`] carry it out, in this process: restarting the gateway is an
//! update's last act, once the member was told its steps, and ends the process, and the call's
//! stream, with it. It takes one at a time; another asked meanwhile is refused `ALREADY_EXISTS`
//! `ERROR_CODE_UPDATING`. The program that runs the gateway hands the updater in, as it hands in
//! the build, since what an update does depends on the install that program is (`koyo_host`); a
//! gateway given none says it doesn't update itself.
//!
//! A local client has another host update by calling that host's `PoolService.Update` through the
//! hosts socket (`front::hosts`), as any call to another host goes: the gateway relays it as it
//! relays any.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use koyo_gateway_control::update::{Outcome, Request, Step};
use koyo_pool_api::convert::refusal;
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_proto::pool::v1 as pb;
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::Status;

use crate::gateway::Gateway;

/// What a member's `Update` is answered with: each step, then how it ended.
pub type Said = UnboundedReceiverStream<Result<pb::UpdateResponse, Status>>;

/// What carries out an update of this host.
pub trait Updater: Send + Sync {
    /// Starts updating this host as `request` asks, on a thread of its own, telling `report` each
    /// step, then how it ended. Restarting this gateway is an update's last act, after that: it
    /// ends this process, and the update's thread with it.
    fn start(&self, request: Request, report: Report);
}

/// Where an update tells how it goes: the stream of the member's call, for as long as it takes
/// what it's told. It holds the one update this host runs at a time until dropped.
pub struct Report {
    said: mpsc::UnboundedSender<Result<pb::UpdateResponse, Status>>,
    /// Whether the member still takes what it's told.
    heard: bool,
    _underway: Underway,
}

impl Report {
    /// Tells the member the update took `step`.
    pub fn step(&mut self, step: Step) {
        self.say(pb::update_response::Kind::Step(step.into()));
    }

    /// Tells the member how the update ended.
    pub fn end(mut self, outcome: Outcome) {
        log::info!("the update ended: {outcome:?}");
        self.say(pb::update_response::Kind::Ended(outcome.into()));
    }

    fn say(&mut self, kind: pb::update_response::Kind) {
        let said = pb::UpdateResponse { kind: Some(kind) };
        if self.heard && self.said.send(Ok(said)).is_err() {
            log::info!("the member that asked to update stopped listening");
            self.heard = false;
        }
    }
}

/// The one update this host runs, from when it's taken until its report is dropped.
struct Underway(Arc<AtomicBool>);

impl Underway {
    fn take(flag: &Arc<AtomicBool>) -> Option<Underway> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Underway(Arc::clone(flag)))
    }
}

impl Drop for Underway {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Has the updater carry out `request`, which `member` asked: what it says, step by step. Refused
/// while an update is under way already; a gateway with no updater says it doesn't update itself.
pub fn start(gateway: &Gateway, member: &str, request: Request) -> Result<Said, Status> {
    let underway = Underway::take(&gateway.updating).ok_or_else(|| {
        let failure = "Koyo is updating on this host already.";
        refusal(&Failure::new(ErrorCode::Updating, failure))
    })?;
    log::info!("{member} asked this host to update to Koyo {}", request.build);
    let (said, saying) = mpsc::unbounded_channel();
    let report = Report {
        said,
        heard: true,
        _underway: underway,
    };
    match &gateway.machine.updater {
        Some(updater) => updater.start(request, report),
        None => report.end(Outcome::Failed(
            "Koyo on this host doesn't update itself.".to_owned(),
        )),
    }
    Ok(UnboundedReceiverStream::new(saying))
}

#[cfg(test)]
mod tests;
