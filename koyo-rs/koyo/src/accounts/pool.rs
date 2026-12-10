//! The pool's Claude accounts as this device's window takes part in them (`koyo_accounts::pool`).
//! The app follows the pool's account in use, accounts, usage
//! readings and servers' tokens through its gateway's local API, on one connection as `crate::pool_records` follows
//! them; while the gateway can't be reached nothing is known of the pool, as remote access is
//! off. What it writes goes to the gateway on a thread of its own, one write after another, so a
//! later switch is never stamped before an earlier one.
//!
//! What the window does with them, while Koyo manages Claude accounts (`service.rs`):
//!
//! - It records the accounts its switcher keeps that the pool doesn't know, and the readings it
//!   measured later than the pool's (`pool::records_of`), once the gateway gave it both kinds
//!   whole, so it never writes over what it hasn't heard; and the account in use after a switch
//!   by hand or by auto-switch, or, while the pool names none, the Mac's login.
//! - It follows the account in use: the switcher's choice is it, so auto-switch decides on it and
//!   each account says whether it's the one, and the Mac's login switches to it when Koyo keeps
//!   its login; and it takes in the pool's readings (`Job::Follow`). A chat's limits, from this
//!   Mac or a host, are the account in use's reading.
//! - The panel lists the pool's accounts this Mac doesn't keep too, with the pool's readings, and
//!   a click makes one the account in use.
//! - It follows the tokens each server was paired with, one per account, and pairs a server with
//!   an account this Mac keeps, or unpairs it (Settings → Remote access).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc;

use futures::StreamExt as _;
use gpui_kit::Context;
use koyo_accounts::pool::{AccountKey, HostToken, PoolView, Write, records_of, token_name};
use koyo_accounts::switcher::AccountsSnapshot;
use koyo_gateway_control::{Bytes, Client, ClientError, GatewayDir, Writing, kinds};

use super::model::{Pooled, Provider, Row};
use super::{Accounts, Job, reading};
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
    let followed = vec![
        kinds::ACCOUNT_IN_USE,
        kinds::ACCOUNT,
        kinds::USAGE,
        kinds::CLAUDE_TOKEN,
    ];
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

impl Accounts {
    /// Records `writes` in the pool, when the window follows one.
    pub(super) fn record(&self, writes: Vec<Write>) {
        let Some(pool) = &self.pool else {
            return;
        };
        if writes.is_empty() {
            return;
        }
        if pool.to.send(writes).is_err() {
            log::error!("the pool's accounts can't be written: their thread ended");
        }
    }

    /// Takes in what a follower heard, and what follows from what changed.
    pub(super) fn pool_heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        let Some(pool) = &mut self.pool else {
            return;
        };
        let before = pool.view.clone();
        let whole = matches!(heard, Heard::Held(_) | Heard::Lost);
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
        self.pool_moved(&before, whole, cx);
    }

    /// What follows from the pool's change from `before`, or from all it says with `whole`, of
    /// each kind of record: the account in use is the switcher's choice and followed by the
    /// Mac's login, the readings are taken in, and the accounts taken again, so what they say
    /// that the pool doesn't is recorded.
    pub(super) fn pool_moved(&mut self, before: &PoolView, whole: bool, cx: &mut Context<Self>) {
        let Some(pool) = &self.pool else {
            return;
        };
        let now = pool.view.clone();
        let adopt = whole || now.usage != before.usage;
        if adopt || now.in_use != before.in_use {
            let readings = adopt.then_some(now.usage);
            self.ask(Job::Follow { choice: now.in_use, readings }, cx);
        } else if now.accounts != before.accounts {
            let read = Job::Read {
                active: false,
                other: None,
            };
            self.ask(read, cx);
        }
        self.show_pool();
        self.seed();
        cx.notify();
    }

    /// Records what the switcher's `accounts` say that the pool doesn't, once the gateway gave
    /// the accounts and their readings whole.
    pub(super) fn record_accounts(&self, accounts: &AccountsSnapshot) {
        let Some(pool) = &self.pool else {
            return;
        };
        if pool.holds() {
            self.record(records_of(accounts, &pool.view));
        }
    }

    /// Names the Mac's login the account in use while the pool names none and Koyo keeps it,
    /// once the gateway gave the account in use's record.
    pub(super) fn seed(&self) {
        let Some(pool) = &self.pool else {
            return;
        };
        if self.running.is_none() || !pool.holds() || pool.view.in_use.is_some() {
            return;
        }
        if let Some(key) = self.view.active().and_then(|row| row.key.as_ref()) {
            self.choose(key);
        }
    }

    /// The pool's marks on the Claude accounts Koyo keeps, and after them a row for each of the
    /// pool's accounts it doesn't, with the pool's reading of it, in use when it's the pool's
    /// choice, as it's then the switcher's; none while Koyo doesn't manage Claude accounts or
    /// follows no pool.
    pub(super) fn show_pool(&mut self) {
        let view = &mut self.view;
        view.rows.retain(Row::kept);
        let pool = (self.pool.as_ref())
            .filter(|_| self.running.is_some())
            .map(|pool| &pool.view);
        let mut kept = BTreeSet::new();
        for row in &mut view.rows {
            let (Some(pool), Some(key)) = (pool, &row.key) else {
                row.pool = None;
                continue;
            };
            let name = key.name();
            row.pool = pool.accounts.contains_key(&name).then_some(Pooled { kept: true });
            kept.insert(name);
        }
        let Some(pool) = pool else {
            return;
        };
        let unkept: Vec<_> = (pool.accounts.iter())
            .filter(|(name, _)| !kept.contains(*name))
            .map(|(name, account)| {
                let in_use = pool.in_use.as_ref() == Some(&account.key);
                reading::pooled_row(name, account, pool.usage.get(name), in_use)
            })
            .collect();
        let at = (view.rows.iter())
            .rposition(|row| row.provider == Provider::Anthropic)
            .map_or(0, |at| at + 1);
        view.rows.splice(at..at, unkept);
    }

    /// Makes `key` the account in use, for every device of the pool.
    pub(super) fn choose(&self, key: &AccountKey) {
        self.record(vec![Write::in_use(key)]);
    }

    /// The Claude accounts this Mac keeps, which a server may be paired with.
    pub(crate) fn kept_logins(&self) -> Vec<AccountKey> {
        (self.view.rows.iter())
            .filter(|row| row.provider == Provider::Anthropic && row.kept())
            .filter_map(|row| row.key.clone())
            .collect()
    }

    /// The tokens the server `server`, by its device id, was paired with, by account.
    pub(crate) fn paired(&self, server: &str) -> Option<&BTreeMap<AccountKey, HostToken>> {
        self.pool.as_ref()?.view.tokens.get(server)
    }

    /// Pairs the server `server`, by its device id, with `account` by `token`, for every device
    /// of the pool, or unpairs it with `None`.
    pub(crate) fn pair(&self, server: &str, account: &AccountKey, token: Option<&HostToken>) {
        let name = token_name(server, account);
        let value = token.map(HostToken::encode);
        self.record(Write::of(kinds::CLAUDE_TOKEN, &name, value).into_iter().collect());
    }
}
