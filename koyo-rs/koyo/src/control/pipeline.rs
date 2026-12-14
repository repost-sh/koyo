//! What every call goes through, on the UI thread: the gate, the receipt of a changing call
//! with a request id, the person's confirmation of a destructive call (but the person's own on a
//! device, who was asked there), the executor, the activity log, and the answer. A call is of
//! one operation, typed through: its input, its output and its receipt are that operation's own.

use gpui_kit::{App, AsyncApp, Task};
use koyo_app_api::{ControlError, Operation, RequestId};

use super::activity::{ActivityKind, Decision};
use super::confirm::Question;
use super::exec::{Exec, Run};
use super::receipts::Lookup;
use super::{Answer, Caller, Control, confirm, gate};

/// A call on its way through: of the operation `Op`, by `caller`, with `input`, answered
/// through `reply`.
pub(crate) struct Pending<Op: Run> {
    pub caller: Caller,
    pub request_id: Option<RequestId>,
    pub input: Op::Input,
    pub reply: Answer<Op::Output>,
}

/// A call the UI thread takes through, whichever its operation.
pub(crate) trait Call: Send {
    /// Takes it through to its answer.
    fn call(self: Box<Self>, cx: &mut App);
}

impl<Op: Run> Call for Pending<Op>
where
    Op::Input: Send,
{
    fn call(self: Box<Self>, cx: &mut App) {
        call(*self, cx);
    }
}

/// Whether `Op` changes anything, so its calls keep a receipt and are logged.
fn changes<Op: Operation>() -> bool {
    !Op::HINTS.read_only
}

/// Takes a call through to its answer.
pub(crate) fn call<Op: Run>(pending: Pending<Op>, cx: &mut App) {
    if let Err(error) = gate::check::<Op>(&pending.caller, &pending.input, cx) {
        return pending.refuse(None, error, cx);
    }
    let receipt = (pending.request_id.clone()).filter(|_| changes::<Op>());
    if let Some(request_id) = &receipt {
        let key = pending.caller.key();
        let lookup = (Control::get_mut(cx).receipts).begin::<Op>(&key, request_id.as_str(), &pending.input);
        match lookup {
            Lookup::New => {}
            Lookup::Replay(result) => return (pending.reply)(result),
            Lookup::Conflict(error) => return pending.refuse(None, error, cx),
        }
    }
    let asked = (pending.caller.confirms_in_window())
        .then(|| Op::confirmation(&pending.caller, &pending.input, cx))
        .flatten();
    match asked {
        Some(questioning) => confirm_then_run(pending, questioning, receipt, cx),
        None => run(pending, receipt, cx),
    }
}

impl<Op: Run> Pending<Op> {
    /// Answers it with `error`, logged as its outcome.
    fn refuse(self, receipt: Option<RequestId>, error: ControlError, cx: &mut App) {
        finish::<Op>(&self.caller, self.reply, receipt, Err(error), cx);
    }
}

/// Asks the person the question `questioning` makes, then runs the call if they confirm it and
/// the caller may still make it.
fn confirm_then_run<Op: Run>(
    pending: Pending<Op>,
    questioning: Task<Result<Question, ControlError>>,
    receipt: Option<RequestId>,
    cx: &mut App,
) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let question = match questioning.await {
            Ok(question) => question,
            Err(error) => return cx.update(|cx| pending.refuse(receipt, error, cx)),
        };
        let asking = cx.update(|cx| confirm::ask(&pending.caller, &question, cx));
        let decision = match asking {
            Ok(asking) => asking.await,
            Err(error) => return cx.update(|cx| pending.refuse(receipt, error, cx)),
        };
        cx.update(|cx| {
            let kind = ActivityKind::Confirmation {
                operation: Op::NAME.to_owned(),
                question: question.message.clone(),
                decision,
            };
            Control::get_mut(cx)
                .activity
                .record(pending.caller.logged(), kind);
            let declined = match decision {
                Decision::Allowed => match gate::check::<Op>(&pending.caller, &pending.input, cx) {
                    Ok(()) => return run(pending, receipt, cx),
                    Err(error) => error,
                },
                Decision::Denied => ControlError::user_declined(format!(
                    "The person cancelled it: {}.",
                    question.message
                )),
                Decision::TimedOut => ControlError::user_declined(format!(
                    "The person didn't confirm it in time: {}.",
                    question.message
                )),
            };
            pending.refuse(receipt, declined, cx);
        });
    })
    .detach();
}

/// Runs the call's executor with its input.
fn run<Op: Run>(pending: Pending<Op>, receipt: Option<RequestId>, cx: &mut App) {
    let Pending {
        caller,
        input,
        reply,
        ..
    } = pending;
    match Op::run(&caller, input, cx) {
        Exec::Ready(result) => finish::<Op>(&caller, reply, receipt, result, cx),
        Exec::Later(running) => cx
            .spawn(async move |cx: &mut AsyncApp| {
                let result = running.await;
                cx.update(|cx| finish::<Op>(&caller, reply, receipt, result, cx));
            })
            .detach(),
    }
}

/// Logs a changing call of `caller`'s, settles its receipt, and answers it through `reply`.
fn finish<Op: Run>(
    caller: &Caller,
    reply: Answer<Op::Output>,
    receipt: Option<RequestId>,
    result: Result<Op::Output, ControlError>,
    cx: &mut App,
) {
    let control = Control::get_mut(cx);
    let key = caller.key();
    if changes::<Op>() {
        let outcome = match &result {
            Ok(output) => Ok(Op::summary(output)),
            Err(error) => Err(error.clone()),
        };
        let operation = Op::NAME.to_owned();
        control
            .activity
            .record(caller.logged(), ActivityKind::Call { operation, outcome });
    }
    if let Some(request_id) = receipt {
        control.receipts.finish::<Op>(&key, request_id.as_str(), &result);
    }
    reply(result);
}
