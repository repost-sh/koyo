//! Receipts of changing calls made with a request id, kept per client, the latest 256, for
//! the app's run: a repeat with the same input gets the first result instead of acting again,
//! and with other input, or of another operation, fails `request_conflict`. Each operation's
//! receipts keep its own input and output (`PerOperation`), so a repeat answers the call's own
//! type.

use std::collections::{HashMap, VecDeque};

use koyo_app_api::{ControlError, ErrorCode, Family, Keeps, Operation, PerOperation, Registered};

/// How many receipts each client keeps.
pub(crate) const KEPT: usize = 256;

/// One call's receipt.
struct Receipt<Op: Operation> {
    request_id: String,
    input: Op::Input,
    /// The result once the call is done; `None` while it runs.
    result: Option<Result<Op::Output, ControlError>>,
}

/// One operation's receipts of one client.
struct OfOperation<Op: Operation>(Vec<Receipt<Op>>);

impl<Op: Operation> Default for OfOperation<Op> {
    fn default() -> Self {
        OfOperation(Vec::new())
    }
}

impl<Op: Operation> Keeps for OfOperation<Op> {
    fn let_go(&mut self, key: &str) {
        self.0.retain(|receipt| receipt.request_id != key);
    }
}

/// Receipts, as each operation keeps its own.
struct Kept;

impl Family for Kept {
    type Of<Op: Operation> = OfOperation<Op>;
}

/// One client's receipts: each request id with its operation's name, oldest first, and each
/// operation's receipts.
#[derive(Default)]
struct Client {
    order: VecDeque<(String, &'static str)>,
    operations: PerOperation<Kept>,
}

/// What a receipt says about a call about to be made.
#[derive(Debug, PartialEq)]
pub(crate) enum Lookup<T> {
    /// No call had this request id: make it, its receipt is kept as running.
    New,
    /// The same call was made: here is its result.
    Replay(Result<T, ControlError>),
    /// Another call had this request id, or this one still runs.
    Conflict(ControlError),
}

/// Every client's receipts.
#[derive(Default)]
pub(crate) struct Receipts {
    clients: HashMap<String, Client>,
}

impl Receipts {
    /// Looks up `request_id` among `client`'s receipts for a call of `Op` with `input`,
    /// keeping a running receipt for a call not made before.
    pub fn begin<Op: Registered>(
        &mut self,
        client: &str,
        request_id: &str,
        input: &Op::Input,
    ) -> Lookup<Op::Output> {
        let client = self.clients.entry(client.to_owned()).or_default();
        let named = (client.order.iter()).find(|(id, _)| id == request_id);
        if let Some((_, operation)) = named {
            if *operation != Op::NAME {
                return Lookup::Conflict(used_for_another(request_id));
            }
            let receipts = &Op::of(&mut client.operations).0;
            return match receipts.iter().find(|receipt| receipt.request_id == request_id) {
                Some(receipt) if receipt.input != *input => {
                    Lookup::Conflict(used_for_another(request_id))
                }
                Some(Receipt {
                    result: Some(result),
                    ..
                }) => Lookup::Replay(result.clone()),
                Some(_) | None => Lookup::Conflict(
                    ControlError::request_conflict(format!(
                        "The call with requestId {request_id} is still running."
                    ))
                    .retryable(true),
                ),
            };
        }
        if client.order.len() == KEPT
            && let Some((oldest, operation)) = client.order.pop_front()
        {
            client.operations.let_go(operation, &oldest);
        }
        client.order.push_back((request_id.to_owned(), Op::NAME));
        Op::of(&mut client.operations).0.push(Receipt {
            request_id: request_id.to_owned(),
            input: input.clone(),
            result: None,
        });
        Lookup::New
    }

    /// Notes how `client`'s call `request_id` of `Op` ended: its receipt keeps `result`, or
    /// goes when the call should be made again rather than repeated.
    pub fn finish<Op: Registered>(
        &mut self,
        client: &str,
        request_id: &str,
        result: &Result<Op::Output, ControlError>,
    ) {
        let Some(client) = self.clients.get_mut(client) else {
            return;
        };
        if kept(result) {
            let receipts = &mut Op::of(&mut client.operations).0;
            if let Some(receipt) = receipts.iter_mut().find(|receipt| receipt.request_id == request_id) {
                receipt.result = Some(result.clone());
            }
        } else {
            client.order.retain(|(id, _)| id != request_id);
            Op::of(&mut client.operations).let_go(request_id);
        }
    }
}

/// The refusal of a request id another call had.
fn used_for_another(request_id: &str) -> ControlError {
    ControlError::request_conflict(format!(
        "The requestId {request_id} was used for another call; use a new one."
    ))
}

/// Whether a call's result is its receipt's: everything but a refusal or a failure worth
/// trying again, which leave the call to be made afresh.
fn kept<T>(result: &Result<T, ControlError>) -> bool {
    match result {
        Ok(_) => true,
        Err(error) => {
            !error.retryable
                && !matches!(
                    error.code,
                    ErrorCode::UserDeclined
                        | ErrorCode::RequestConflict
                        | ErrorCode::ScopeDenied
                        | ErrorCode::ControlDisabled
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use koyo_app_api::ops::project::{ProjectInput, ProjectSelect};
    use koyo_app_api::ops::tab::{TabReopen, TabReopenInput};

    use super::*;

    fn select(project: &str) -> ProjectInput {
        ProjectInput {
            project: project.into(),
        }
    }

    fn selected(project: &str) -> koyo_app_api::ops::project::ProjectOutput {
        koyo_app_api::ops::project::ProjectOutput {
            project: koyo_app_api::ops::shared::ProjectInfo {
                path: project.into(),
                name: project.into(),
                selected: true,
                error: None,
                worktrees: Vec::new(),
                key: koyo_app_api::ops::shared::ProjectKey::Minted { id: project.into() },
            },
        }
    }

    #[test]
    fn a_repeat_gets_the_first_result_and_other_input_conflicts() {
        let mut receipts = Receipts::default();
        let begin = |receipts: &mut Receipts, client, project| {
            receipts.begin::<ProjectSelect>(client, "r1", &select(project))
        };
        assert_eq!(begin(&mut receipts, "a", "x"), Lookup::New);
        let running = begin(&mut receipts, "a", "x");
        assert!(matches!(running, Lookup::Conflict(error) if error.retryable));
        receipts.finish::<ProjectSelect>("a", "r1", &Ok(selected("x")));
        assert_eq!(
            begin(&mut receipts, "a", "x"),
            Lookup::Replay(Ok(selected("x")))
        );
        assert!(matches!(
            begin(&mut receipts, "a", "y"),
            Lookup::Conflict(error) if !error.retryable
        ));
        let other = receipts.begin::<TabReopen>("a", "r1", &TabReopenInput::default());
        assert!(matches!(other, Lookup::Conflict(error) if !error.retryable));
        assert_eq!(begin(&mut receipts, "b", "y"), Lookup::New);
    }

    #[test]
    fn a_declined_call_keeps_no_receipt() {
        let mut receipts = Receipts::default();
        let first = receipts.begin::<ProjectSelect>("a", "r1", &select("x"));
        assert_eq!(first, Lookup::New);
        receipts.finish::<ProjectSelect>("a", "r1", &Err(ControlError::user_declined("no")));
        let again = receipts.begin::<ProjectSelect>("a", "r1", &select("y"));
        assert_eq!(again, Lookup::New);
    }

    #[test]
    fn keeps_the_latest_receipts() {
        let mut receipts = Receipts::default();
        for n in 0..=KEPT {
            let id = format!("r{n}");
            let begun = receipts.begin::<ProjectSelect>("a", &id, &select("x"));
            assert_eq!(begun, Lookup::New);
            receipts.finish::<ProjectSelect>("a", &id, &Ok(selected("x")));
        }
        let oldest = receipts.begin::<ProjectSelect>("a", "r0", &select("y"));
        assert_eq!(oldest, Lookup::New);
        assert_eq!(
            receipts.begin::<ProjectSelect>("a", "r2", &select("x")),
            Lookup::Replay(Ok(selected("x")))
        );
    }
}
