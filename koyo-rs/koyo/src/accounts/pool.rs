//! The pool's Claude accounts as this device's window takes part in them (`koyo_accounts::pool`):
//! each account with its token, the account in use, which every device's chats and terminals run
//! as, and each one's last reading. The window follows them through its gateway's local API, on
//! one connection as `crate::pool_records` follows them, the gateway started when none runs,
//! whether remote access is on or off; while it can't be reached nothing is known of the pool.
//! What it writes goes to the gateway on a thread of its own, one write after another, so a later
//! switch is never stamped before an earlier one; the rows change as the gateway gives the write
//! back, as it gives another device's, and what asked for the write hears whether it was taken,
//! to tell the person when it wasn't.

use std::future::Future;
use std::sync::mpsc;

use futures::StreamExt as _;
use futures::channel::oneshot;
use gpui_kit::{Context, SharedString};
use koyo_accounts::pool::{Email, PoolView, SetupToken, Write};
use koyo_gateway_control::{Bytes, OwnGateway, Writing, kinds};

use super::model::Provider;
use super::{Accounts, reading};
use crate::blocking::{self, Blocking};
use crate::pool_records::{self, Heard, Said};
use crate::remote_access::looks;

/// Writes to make together, and where to say whether the gateway took them.
pub struct Batch {
    pub writes: Vec<Write>,
    pub done: oneshot::Sender<Result<(), SharedString>>,
}

/// The pool as the window follows it, and where its writes go.
pub struct Pool {
    pub view: PoolView,
    /// Whether the gateway gave the records whole since it was last reached.
    held: bool,
    /// The writes' thread, which writes each batch in order.
    to: mpsc::Sender<Batch>,
}

impl Pool {
    /// A pool not yet heard of, whose writes go to `to`.
    pub(super) fn new(to: mpsc::Sender<Batch>) -> Pool {
        Pool {
            view: PoolView::default(),
            held: false,
            to,
        }
    }

    /// Whether the gateway gave the records whole since it was last reached.
    pub fn holds(&self) -> bool {
        self.held
    }

    fn take(&mut self, said: &[Said]) {
        for said in said {
            self.view.take(&said.key, said.bytes.as_deref());
        }
    }
}

/// Follows the pool through the gateway of the data folder `data`, into `accounts`, for as long
/// as the app runs; `None` when no thread could be started, which is logged.
pub fn follow(data: &std::path::Path, cx: &mut Context<Accounts>) -> Option<Pool> {
    let gateway = pool_records::own_gateway(data)?;
    let followed = vec![kinds::ACCOUNT_IN_USE, kinds::ACCOUNT, kinds::USAGE];
    let following = gateway.clone();
    let mut hearing = pool_records::follow("accounts-pool", following, followed, looks(cx))?;
    let (writes, written) = mpsc::channel::<Batch>();
    let writing = blocking::thread("accounts-pool-writes", move |may| {
        for Batch { writes, done } in written {
            done.send(write(&gateway, &writes, may)).ok();
        }
    });
    if let Err(error) = writing {
        log::error!("can't write the pool's accounts: {error}");
        return None;
    }
    cx.spawn(async move |this, cx| {
        while let Some(heard) = hearing.next().await {
            if this
                .update(cx, |accounts, cx| accounts.pool_heard(heard, cx))
                .is_err()
            {
                return;
            }
        }
    })
    .detach();
    Some(Pool::new(writes))
}

/// Writes `batch` to `gateway`, started if none runs, in order: done, or why not, the first
/// write that wasn't taken saying, each logged by its key alone.
fn write(gateway: &OwnGateway, batch: &[Write], _: Blocking<'_>) -> Result<(), SharedString> {
    let client = gateway.connect().map_err(|error| {
        log::warn!("the pool's accounts can't be written ({error}): {batch:?}");
        SharedString::from(format!("Koyo can't reach its gateway: {error}."))
    })?;
    let mut done = Ok(());
    for write in batch {
        let key = write.key.clone();
        let written = match write.value.clone().map(Bytes::try_from).transpose() {
            Ok(Some(bytes)) => (client.write(key, Writing::Bytes(&bytes)))
                .map(drop)
                .map_err(|failure| failure.to_string()),
            Ok(None) => (client.write(key, Writing::Removed))
                .map(drop)
                .map_err(|failure| failure.to_string()),
            Err(error) => Err(error),
        };
        if let Err(error) = written {
            log::warn!("{write:?} couldn't be recorded in the pool: {error}");
            done = done.and(Err(format!("The gateway didn't take it: {error}.").into()));
        }
    }
    done
}

/// Why an account can't be added.
const ADDED_ALREADY: &str = "That account is added already.";

/// Why a write didn't reach the gateway: no pool is followed, as with no data folder, or the
/// writes' thread ended.
const UNWRITTEN: &str = "Koyo can't write to the pool.";

impl Accounts {
    /// Records `writes` in the pool: done once the gateway took them, or why it didn't.
    pub(super) fn record(
        &self,
        writes: Vec<Write>,
    ) -> impl Future<Output = Result<(), SharedString>> + use<> {
        let (done, written) = oneshot::channel();
        if let Some(pool) = &self.pool
            && pool.to.send(Batch { writes, done }).is_err()
        {
            log::error!("the pool's accounts can't be written: their thread ended");
        }
        async move { written.await.unwrap_or_else(|_| Err(UNWRITTEN.into())) }
    }

    /// Takes in what a follower heard, and shows the pool's accounts as they now are.
    pub(super) fn pool_heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        let Some(pool) = &mut self.pool else {
            return;
        };
        match heard {
            Heard::Held(said) => {
                pool.view = PoolView::default();
                pool.take(&said);
                pool.held = true;
            }
            Heard::Taken(said) => pool.take(&said),
            Heard::Lost => {
                pool.view = PoolView::default();
                pool.held = false;
            }
        }
        self.show_pool();
        if self.view.rows.is_empty() {
            self.trigger.close(cx);
        }
        cx.notify();
    }

    /// The pool's accounts as the panel's rows, by email, ahead of the Google profiles: each
    /// with its last reading, the account in use marked.
    pub(super) fn show_pool(&mut self) {
        let rows = &mut self.view.rows;
        rows.retain(|row| row.provider != Provider::Anthropic);
        let Some(pool) = &self.pool else {
            return;
        };
        let pool = &pool.view;
        let claude = (pool.accounts.iter()).map(|(email, token)| {
            let in_use = pool.in_use.as_ref() == Some(email);
            reading::row(email, token, pool.usage.get(email), in_use)
        });
        rows.splice(0..0, claude.collect::<Vec<_>>());
    }

    /// Makes `email`'s account the one in use, for every device of the pool.
    pub(crate) fn choose(
        &self,
        email: &Email,
    ) -> impl Future<Output = Result<(), SharedString>> + use<> {
        self.record(vec![Write::in_use(Some(email))])
    }

    /// Whether `email`'s account can be added: not while the pool has it already.
    pub(crate) fn addable(&self, email: &Email) -> Result<(), SharedString> {
        if self.pool().is_some_and(|pool| pool.accounts.contains_key(email)) {
            return Err(ADDED_ALREADY.into());
        }
        Ok(())
    }

    /// Adds `email`'s account, given `token`, for every device of the pool, where it can be
    /// ([`Self::addable`]); while the pool gives no account (`PoolView::given`), as with none in
    /// use, it's the one in use from the same batch on, so every device runs as it at once.
    pub(crate) fn add(
        &self,
        email: &Email,
        token: &SetupToken,
    ) -> Result<impl Future<Output = Result<(), SharedString>> + use<>, SharedString> {
        self.addable(email)?;
        let mut writes = vec![Write::account(email, Some(token))];
        if self.pool().is_some_and(|pool| pool.given().is_none()) {
            writes.push(Write::in_use(Some(email)));
        }
        Ok(self.record(writes))
    }

    /// Gives `email`'s account `token` in place of the one it had, for every device of the pool.
    pub(crate) fn replace(
        &self,
        email: &Email,
        token: &SetupToken,
    ) -> impl Future<Output = Result<(), SharedString>> + use<> {
        self.record(vec![Write::account(email, Some(token))])
    }

    /// Removes `email`'s account and its reading, for every device of the pool. The account in
    /// use stays as it was: while it names an account the pool hasn't, none is given
    /// (`PoolView::given`).
    pub(crate) fn remove(
        &self,
        email: &Email,
    ) -> impl Future<Output = Result<(), SharedString>> + use<> {
        self.record(vec![Write::account(email, None), Write::usage(email, None)])
    }

    /// What the pool says, once the gateway gave its records whole.
    pub(crate) fn pool(&self) -> Option<&PoolView> {
        (self.pool.as_ref())
            .filter(|pool| pool.holds())
            .map(|pool| &pool.view)
    }
}
