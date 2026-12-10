//! The pool's Claude accounts as this device's window takes part in them (`koyo_accounts::pool`):
//! each account with its token, the account in use, which every device's chats and terminals run
//! as, and each one's last reading. The window follows them through its gateway's local API, on
//! one connection as `crate::pool_records` follows them; while the gateway can't be reached
//! nothing is known of the pool, as remote access is off. What it writes goes to the gateway on a
//! thread of its own, one write after another, so a later switch is never stamped before an
//! earlier one; the rows change as the gateway gives the write back, as it gives another
//! device's.

use std::sync::mpsc;

use futures::StreamExt as _;
use gpui_kit::{Context, SharedString};
use koyo_accounts::pool::{Email, PoolView, SetupToken, Write};
use koyo_gateway_control::{Bytes, Client, ClientError, GatewayDir, Writing, kinds};

use super::model::Provider;
use super::{Accounts, reading};
use crate::blocking::{self, Blocking};
use crate::pool_records::{self, Heard, Said};
use crate::remote_access::looks;

/// The pool as the window follows it, and where its writes go.
pub struct Pool {
    pub view: PoolView,
    /// Whether the gateway gave the records whole since it was last reached.
    held: bool,
    /// The writes' thread, which writes each batch in order.
    to: mpsc::Sender<Vec<Write>>,
}

impl Pool {
    /// A pool not yet heard of, whose writes go to `to`.
    pub(super) fn new(to: mpsc::Sender<Vec<Write>>) -> Pool {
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
    let dir = GatewayDir::in_data(data);
    let followed = vec![kinds::ACCOUNT_IN_USE, kinds::ACCOUNT, kinds::USAGE];
    let mut hearing = pool_records::follow("accounts-pool", dir.clone(), followed, looks(cx))?;
    let (writes, written) = mpsc::channel::<Vec<Write>>();
    let writing = blocking::thread("accounts-pool-writes", move |may| {
        for batch in written {
            write(&dir, &batch, may);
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

/// Writes `batch` to the gateway in `dir`, in order; what couldn't be written is logged, by its
/// key alone.
fn write(dir: &GatewayDir, batch: &[Write], _: Blocking<'_>) {
    let mut client = match Client::connect(dir) {
        Ok(client) => client,
        Err(error) => {
            return log::debug!("the pool's accounts can't be written ({error}): {batch:?}");
        }
    };
    for write in batch {
        let key = write.key.clone();
        let written = match write.value.clone().map(Bytes::try_from).transpose() {
            Ok(Some(bytes)) => client.write(key, Writing::Bytes(&bytes)).map(drop),
            Ok(None) => client.write(key, Writing::Removed).map(drop),
            Err(error) => Err(ClientError::from(std::io::Error::other(error))),
        };
        if let Err(error) = written {
            log::warn!("{write:?} couldn't be recorded in the pool: {error}");
        }
    }
}

/// Why an account can't be added.
const ADDED_ALREADY: &str = "That account is added already.";
/// Why nothing can be written to the pool.
const NO_POOL: &str = "Turn on Remote access to keep Claude accounts.";

impl Accounts {
    /// Records `writes` in the pool, when the window follows one.
    pub(super) fn record(&self, writes: Vec<Write>) {
        let Some(pool) = &self.pool else {
            return;
        };
        if pool.to.send(writes).is_err() {
            log::error!("the pool's accounts can't be written: their thread ended");
        }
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
    pub(crate) fn choose(&self, email: &Email) {
        self.record(vec![Write::in_use(Some(email))]);
    }

    /// Whether `email`'s account can be added: not while the pool has it already, or with no
    /// pool.
    pub(crate) fn addable(&self, email: &Email) -> Result<(), SharedString> {
        let pool = self.pool().ok_or(NO_POOL)?;
        if pool.accounts.contains_key(email) {
            return Err(ADDED_ALREADY.into());
        }
        Ok(())
    }

    /// Adds `email`'s account, given `token`, for every device of the pool, where it can be
    /// ([`Self::addable`]).
    pub(crate) fn add(&self, email: &Email, token: &SetupToken) -> Result<(), SharedString> {
        self.addable(email)?;
        self.record(vec![Write::account(email, Some(token))]);
        Ok(())
    }

    /// Gives `email`'s account `token` in place of the one it had, for every device of the pool.
    pub(crate) fn replace(&self, email: &Email, token: &SetupToken) -> Result<(), SharedString> {
        self.pool().ok_or(NO_POOL)?;
        self.record(vec![Write::account(email, Some(token))]);
        Ok(())
    }

    /// Removes `email`'s account and its reading, for every device of the pool; none is in use
    /// after the one that was.
    pub(crate) fn remove(&self, email: &Email) {
        let Some(pool) = self.pool() else {
            return;
        };
        let mut writes = vec![Write::account(email, None), Write::usage(email, None)];
        if pool.in_use.as_ref() == Some(email) {
            writes.push(Write::in_use(None));
        }
        self.record(writes);
    }

    /// What the pool says, once the gateway gave its records whole.
    pub(crate) fn pool(&self) -> Option<&PoolView> {
        (self.pool.as_ref())
            .filter(|pool| pool.holds())
            .map(|pool| &pool.view)
    }
}
