//! The pool's Claude accounts as this device's window takes part in them (`docs/hosts.md` 5.2,
//! H15; `koyo_accounts::pool`). The app follows the pool's account in use, accounts and usage
//! readings through its gateway's local API, each kind as `crate::pool_records` follows one;
//! while the gateway can't be reached nothing is known of the pool, as remote access is off. What it writes
//! goes to the gateway on a thread of its own, one write after another, so a later switch is
//! never stamped before an earlier one.
//!
//! What the window does with them, while Koyo manages Claude accounts (`service.rs`):
//!
//! - It records the accounts its switcher keeps that the pool doesn't know, and the readings it
//!   measured later than the pool's (`pool::records_of`), once the gateway gave it both kinds
//!   whole, so it never writes over what it hasn't heard; and the account in use after a switch
//!   by hand or by auto-switch, or, while the pool names none, the Mac's login.
//! - It follows the account in use: the Mac's login switches to it when Koyo keeps its login
//!   (`Job::Follow`), and auto-switch decides on it (`pool::ChoiceHost`). It takes in the pool's
//!   readings (`Job::Adopt`). A chat's limits, from this Mac or a host, are the account in use's
//!   reading.
//! - The panel lists the pool's accounts this Mac doesn't keep too, with the pool's readings, and
//!   a click makes one the account in use. Each account's token for hosts is given, replaced or
//!   removed in Settings → Accounts, and lives in its record alone.

use std::collections::BTreeSet;
use std::sync::mpsc;

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::Context;
use koyo_accounts::pool::{self, AccountKey, HostToken, PoolAccount, PoolView, Write, records_of};
use koyo_accounts::switcher::AccountsSnapshot;
use koyo_gateway_control::{Bytes, Client, ClientError, GatewayDir, Key, Writing};

use super::model::{Pooled, Provider, Row};
use super::{Accounts, Job, reading};
use crate::blocking::{self, Blocking};
use crate::pool_records::{self, Heard, Said};

/// The kinds of record the window follows.
const KINDS: [&str; 3] = [pool::IN_USE, pool::ACCOUNT, pool::USAGE];

/// The pool as the window follows it, and where its writes go.
pub struct Pool {
    pub view: PoolView,
    /// The kinds the gateway gave whole since it was last reached.
    held: BTreeSet<&'static str>,
    to: Gateway,
}

enum Gateway {
    /// The writes' thread.
    Writer(mpsc::Sender<Vec<Write>>),
    /// A test's stand-in, which keeps what's written and gives it back as a gateway would.
    #[cfg(test)]
    Test(TestPool),
}

/// The stand-in for the gateway a test sets before `crate::init`: what the window wrote, in
/// order. What the gateway gives its followers, the window's writes and the other devices', the
/// test says to the window itself ([`Heard`]).
#[cfg(test)]
#[derive(Clone, Default)]
pub struct TestPool(pub std::sync::Arc<std::sync::Mutex<Vec<Write>>>);

#[cfg(test)]
impl gpui_kit::Global for TestPool {}

impl Pool {
    /// Whether the gateway gave the records of every kind in `kinds` whole.
    pub fn holds(&self, kinds: &[&str]) -> bool {
        kinds.iter().all(|kind| self.held.contains(kind))
    }

    fn take(&mut self, said: &[Said]) {
        for said in said {
            (self.view).take(&said.kind, &said.name, said.bytes.as_deref());
        }
    }
}

/// Follows the pool through the gateway of the data folder `data`, into `accounts`, for as long
/// as the app runs; `None` when no thread could be started, which is logged.
pub fn follow(data: &std::path::Path, cx: &mut Context<Accounts>) -> Option<Pool> {
    let dir = GatewayDir::in_data(data);
    let (heard, mut hearing) = unbounded();
    for kind in KINDS {
        let (dir, heard) = (dir.clone(), heard.clone());
        let following = blocking::thread(&format!("accounts-pool-{kind}"), move |may| {
            pool_records::follow(&dir, kind, &heard, may);
        });
        if let Err(error) = following {
            log::error!("can't follow the pool's {kind} records: {error}");
            return None;
        }
    }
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
    Some(Pool {
        view: PoolView::default(),
        held: BTreeSet::new(),
        to: Gateway::Writer(writes),
    })
}

/// A pool on a test's stand-in for the gateway, which gives nothing until the test says it.
#[cfg(test)]
pub fn stand_in(test: TestPool) -> Pool {
    Pool {
        view: PoolView::default(),
        held: BTreeSet::new(),
        to: Gateway::Test(test),
    }
}

/// Writes `batch` to the gateway in `dir`, in order; what couldn't be written is logged, by kind
/// and name alone.
fn write(dir: &GatewayDir, batch: &[Write], _: Blocking<'_>) {
    let mut client = match Client::connect(dir) {
        Ok(client) => client,
        Err(error) => {
            return log::debug!("the pool's accounts can't be written ({error}): {batch:?}");
        }
    };
    for write in batch {
        let key = (write.kind.parse()).and_then(|kind| {
            Ok(Key {
                kind,
                name: write.name.parse()?,
            })
        });
        let value = write.value.clone().map(Bytes::try_from).transpose();
        let written = match (key, value) {
            (Ok(key), Ok(Some(bytes))) => client.write(key, Writing::Bytes(&bytes)).map(drop),
            (Ok(key), Ok(None)) => client.write(key, Writing::Removed).map(drop),
            (Err(error), _) | (_, Err(error)) => {
                Err(ClientError::from(std::io::Error::other(error)))
            }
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
        match &pool.to {
            Gateway::Writer(thread) => {
                if thread.send(writes).is_err() {
                    log::error!("the pool's accounts can't be written: their thread ended");
                }
            }
            #[cfg(test)]
            Gateway::Test(test) => test.0.lock().unwrap().extend(writes),
        }
    }

    /// Takes in what a follower heard, and what follows from what changed.
    pub(super) fn pool_heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        let Some(pool) = &mut self.pool else {
            return;
        };
        let before = pool.view.clone();
        let whole = matches!(heard, Heard::Held(..) | Heard::Lost(_));
        match heard {
            Heard::Held(kind, said) => {
                pool.view.forget(kind);
                pool.take(&said);
                pool.held.insert(kind);
            }
            Heard::Taken(said) => pool.take(&said),
            Heard::Lost(kind) => {
                pool.view.forget(kind);
                pool.held.remove(kind);
            }
        }
        self.pool_moved(&before, whole, cx);
    }

    /// What follows from the pool's change from `before`, or from all it says with `whole`: the
    /// account in use is auto-switch's and followed by the Mac's login, the readings are taken
    /// in, and the accounts taken again, so what they say that the pool doesn't is recorded.
    pub(super) fn pool_moved(&mut self, before: &PoolView, whole: bool, cx: &mut Context<Self>) {
        let Some(pool) = &self.pool else {
            return;
        };
        let now = pool.view.clone();
        if let Some(running) = &self.running {
            running.service.choice.set(now.in_use.clone());
        }
        if (whole || now.in_use != before.in_use)
            && let Some(key) = now.in_use
        {
            self.ask(Job::Follow(key), cx);
        }
        if whole || now.usage != before.usage {
            self.ask(Job::Adopt(now.usage), cx);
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
        if pool.holds(&[pool::ACCOUNT, pool::USAGE]) {
            self.record(records_of(accounts, &pool.view));
        }
    }

    /// Names the Mac's login the account in use while the pool names none and Koyo keeps it,
    /// once the gateway gave the account in use's record.
    pub(super) fn seed(&self) {
        let Some(pool) = &self.pool else {
            return;
        };
        if self.running.is_none() || !pool.holds(&[pool::IN_USE]) || pool.view.in_use.is_some() {
            return;
        }
        if let Some(key) = self.view.active().and_then(|row| row.key.as_ref()) {
            self.choose(key);
        }
    }

    /// The pool's marks on the Claude accounts Koyo keeps, and after them a row for each of the
    /// pool's accounts it doesn't, with the pool's reading of it; none while Koyo doesn't manage
    /// Claude accounts or follows no pool.
    pub(super) fn show_pool(&mut self) {
        let view = &mut self.view;
        view.rows.retain(Row::kept);
        let pool = (self.pool.as_ref())
            .filter(|_| self.running.is_some())
            .map(|pool| &pool.view);
        let chosen = pool.and_then(|pool| pool.in_use.clone()).or_else(|| {
            let active = view.active().filter(|_| pool.is_some());
            active.and_then(|row| row.key.clone())
        });
        let mut kept = BTreeSet::new();
        for row in &mut view.rows {
            let (Some(pool), Some(key)) = (pool, &row.key) else {
                row.pool = None;
                continue;
            };
            let name = key.name();
            row.pool = pool.accounts.get(&name).map(|account| Pooled {
                in_use: chosen.as_ref() == Some(key),
                token: account.token.as_ref().map(HostToken::given_at),
                kept: true,
            });
            kept.insert(name);
        }
        let Some(pool) = pool else {
            return;
        };
        let unkept: Vec<_> = (pool.accounts.iter())
            .filter(|(name, _)| !kept.contains(*name))
            .map(|(name, account)| {
                let in_use = chosen.as_ref() == Some(&account.key);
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
        self.record(vec![in_use(key)]);
    }

    /// Gives the account the pool knows as `name` its token for hosts, or takes it away with
    /// `None`.
    pub(crate) fn give_token(&self, name: &str, token: Option<HostToken>) {
        let Some(account) = (self.pool.as_ref()).and_then(|pool| pool.view.accounts.get(name))
        else {
            return;
        };
        let given = PoolAccount {
            token,
            ..account.clone()
        };
        self.record(vec![Write {
            kind: pool::ACCOUNT,
            name: name.to_owned(),
            value: Some(given.encode()),
        }]);
    }
}

/// The record that makes `key` the account in use.
pub fn in_use(key: &AccountKey) -> Write {
    Write {
        kind: pool::IN_USE,
        name: pool::IN_USE_NAME.to_owned(),
        value: Some(key.encode()),
    }
}
