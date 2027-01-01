//! The accounts as the person on a device of the pool, a phone, picks among them: followed there
//! as the sidebar's panel shows them, and one made the one in use, as a click in the panel makes
//! it (`Accounts::switch`). A pick is the person's alone: an agent, or another client whatever the
//! person allowed it, is refused, and no operation of the registry makes one, so none has a tool
//! of it.

use gpui_kit::App;
use koyo_app_api::accounts::{AccountPick, PICK_ACCOUNT, PickableAccount, PickableAccounts};
use koyo_app_api::ops::accounts::AccountProvider;
use koyo_app_api::ops::shared::NoInput;
use koyo_app_api::rpc::{Follow as _, FollowAccounts};
use koyo_app_api::{ControlError, ErrorCode};
use koyo_proto::app::v1 as pb;
use koyo_rpc::call::Invalid;

use super::activity::ActivityKind;
use super::exec;
use super::follows::{Feeds, Followed, Hub, mark};
use super::{Answer, Caller, Control};
use crate::accounts::{self, Provider};

/// The accounts as they are now: Claude's, then Google's.
pub(super) fn pickable(cx: &App) -> PickableAccounts {
    let Some(accounts) = accounts::try_accounts(cx) else {
        return PickableAccounts::default();
    };
    let now = accounts::now();
    let view = accounts.read(cx).shown();
    let of = |provider| {
        view.rows_for(shown(provider)).map(move |row| PickableAccount {
            id: row.number.clone(),
            account: exec::account(provider, row, now),
        })
    };
    PickableAccounts {
        accounts: of(AccountProvider::Claude)
            .chain(of(AccountProvider::Antigravity))
            .chain(of(AccountProvider::Grok))
            .collect(),
    }
}

/// The app's own `provider`.
fn shown(provider: AccountProvider) -> Provider {
    match provider {
        AccountProvider::Claude => Provider::Anthropic,
        AccountProvider::Antigravity => Provider::Google,
        AccountProvider::Grok => Provider::Grok,
    }
}

impl Followed for FollowAccounts {
    type Request = pb::FollowAccountsRequest;
    type Asked = NoInput;
    type Key = ();
    type State = PickableAccounts;
    type Message = pb::FollowAccountsResponse;

    fn asked(request: Self::Request) -> Result<NoInput, Invalid> {
        Self::follow_input(request)
    }

    /// As the panel's opening does, it has Google's quota read if its reading is old.
    fn resolve(NoInput {}: NoInput, _: &Caller, cx: &mut App) -> Result<(), ControlError> {
        accounts::looked_at(cx);
        if Control::get(cx).hub.accounts_observer.is_none() {
            let observer = accounts::try_accounts(cx)
                .map(|accounts| cx.observe(&accounts, |_, cx| mark::<FollowAccounts>(cx)));
            Control::get_mut(cx).hub.accounts_observer = observer;
        }
        Ok(())
    }

    fn read((): &(), cx: &mut App) -> Result<PickableAccounts, ControlError> {
        Ok(pickable(cx))
    }

    fn message(state: PickableAccounts) -> Self::Message {
        Self::follow_response(state)
    }

    fn feeds(hub: &mut Hub) -> &mut Feeds<Self> {
        &mut hub.accounts
    }
}

/// A pick a session asked for: who asks, the account, and where it's answered.
pub(crate) struct Picking {
    pub caller: Caller,
    pub pick: AccountPick,
    pub reply: Answer<()>,
}

impl Picking {
    /// Makes the account the one in use, answered once that's taken.
    pub(super) fn start(self, cx: &mut App) {
        let switching = if self.caller.device.is_some() {
            switch(&self.pick, cx)
        } else {
            Err(ControlError::new(
                ErrorCode::ScopeDenied,
                "Only the person switches accounts, in Koyo or on a device of theirs.",
            ))
        };
        let (name, switched) = match switching {
            Ok(switching) => switching,
            Err(error) => return self.finish(Err(error), cx),
        };
        cx.spawn(async move |cx| {
            let switched = (switched.await)
                .map(|()| format!("Switched to {name}"))
                .map_err(|why| ControlError::internal(why).retryable(true));
            cx.update(|cx| self.finish(switched, cx));
        })
        .detach();
    }

    /// Answers it with `outcome`, logged.
    fn finish(self, outcome: Result<String, ControlError>, cx: &mut App) {
        let kind = ActivityKind::Call {
            operation: PICK_ACCOUNT.to_owned(),
            outcome: outcome.clone(),
        };
        (Control::get_mut(cx).activity).record(self.caller.logged(), kind);
        (self.reply)(outcome.map(drop));
    }
}

/// Starts making the account `pick` names the one in use: its name, and what comes once it's
/// taken, or why it wasn't.
fn switch(pick: &AccountPick, cx: &mut App) -> Result<(String, accounts::Switched), ControlError> {
    let gone = || ControlError::not_found("Koyo has no such account any more.");
    let accounts = accounts::try_accounts(cx).ok_or_else(gone)?;
    accounts.update(cx, |accounts, cx| {
        let row = (accounts.shown().rows_for(shown(pick.provider)))
            .find(|row| row.number == pick.id)
            .cloned()
            .ok_or_else(gone)?;
        Ok((row.email.to_string(), accounts.switch(&row, cx)))
    })
}
