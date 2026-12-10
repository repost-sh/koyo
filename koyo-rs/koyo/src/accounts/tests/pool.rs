//! The pool's Claude accounts as the window takes part in them, with the receiving end of the
//! window's writes standing in for the gateway: what the window writes is taken and given back to
//! it as the gateway gives its followers what it took, or refused; another device's writes are
//! said to the window as the gateway would give them.

use std::sync::mpsc::{self, Receiver};

use gpui_kit::{Entity, TestAppContext};
use koyo_accounts::pool::{Email, SetupToken, Write};
use koyo_gateway_control::kinds::ACCOUNT_IN_USE;

use super::on;
use crate::accounts::Accounts;
use crate::accounts::pool::{Batch, Pool};
use crate::pool_records::{Heard, Said};

/// A token `claude setup-token` could have printed for `email`, given now.
pub(crate) fn token(email: &str) -> SetupToken {
    let shown = email.replace(['@', '.'], "-");
    SetupToken::new(&format!("sk-ant-oat01-{shown}-stand-in"), super::super::now()).unwrap()
}

pub(crate) fn email(typed: &str) -> Email {
    Email::new(typed).unwrap()
}

/// `accounts` following a pool whose gateway gave its records whole, `records`; and where their
/// writes come, which a gateway would take.
pub(crate) fn pool_on(
    accounts: &Entity<Accounts>,
    records: &[Write],
    cx: &mut TestAppContext,
) -> Receiver<Batch> {
    let (writes, written) = mpsc::channel();
    accounts.update(cx, |accounts, _| accounts.pool = Some(Pool::new(writes)));
    let said = records.iter().map(said_back).collect();
    heard(accounts, Heard::Held(said), cx);
    written
}

pub(crate) fn heard(accounts: &Entity<Accounts>, heard: Heard, cx: &mut TestAppContext) {
    accounts.update(cx, |accounts, cx| accounts.pool_heard(heard, cx));
    cx.run_until_parked();
}

/// What the window wrote since this was asked last, which the gateway takes and gives back to it.
pub(crate) fn given_back(
    accounts: &Entity<Accounts>,
    gateway: &Receiver<Batch>,
    cx: &mut TestAppContext,
) -> Vec<Write> {
    let mut written = Vec::new();
    for Batch { writes, done } in gateway.try_iter() {
        done.send(Ok(())).unwrap();
        written.extend(writes);
    }
    let said = written.iter().map(said_back).collect();
    heard(accounts, Heard::Taken(said), cx);
    written
}

/// What the window wrote since this was asked last, which the gateway refuses, saying `why`.
pub(crate) fn refused(gateway: &Receiver<Batch>, why: &str, cx: &mut TestAppContext) -> Vec<Write> {
    let mut written = Vec::new();
    for Batch { writes, done } in gateway.try_iter() {
        done.send(Err(why.to_owned().into())).unwrap();
        written.extend(writes);
    }
    cx.run_until_parked();
    written
}

/// A write, as the gateway gives it back to its followers.
pub(crate) fn said_back(write: &Write) -> Said {
    Said {
        key: write.key.clone(),
        bytes: write.value.clone(),
    }
}

/// The records of ana's and bob's accounts, ana's in use.
pub(crate) fn ana_and_bob() -> Vec<Write> {
    let (ana, bob) = (email("ana@example.com"), email("bob@example.com"));
    vec![
        Write::account(&ana, Some(&token("ana@example.com"))),
        Write::account(&bob, Some(&token("bob@example.com"))),
        Write::in_use(Some(&ana)),
    ]
}

/// The Claude rows, each email with whether it's in use.
fn claude(accounts: &Accounts) -> Vec<(String, bool)> {
    (accounts.view.rows.iter())
        .filter(|row| row.key.is_some())
        .map(|row| (row.email.to_string(), row.in_use))
        .collect()
}

#[gpui_kit::test]
fn the_pools_accounts_are_the_rows_by_email_and_none_once_the_gateway_is_lost(
    cx: &mut TestAppContext,
) {
    let accounts = on(cx);
    let carl = email("carl@example.com");
    let mut records = ana_and_bob();
    records.insert(0, Write::account(&carl, Some(&token("carl@example.com"))));
    let gateway = pool_on(&accounts, &records, cx);
    accounts.read_with(cx, |accounts, _| {
        let rows = [
            ("ana@example.com", true),
            ("bob@example.com", false),
            ("carl@example.com", false),
        ];
        let rows = rows.map(|(email, in_use)| (email.to_owned(), in_use));
        assert_eq!(claude(accounts), rows);
        let a_year_on = super::super::now() + 364. * 86_400.;
        let ana = &accounts.view.rows[0];
        assert!(ana.expires_at.is_some_and(|at| at > a_year_on), "until its token runs out");
    });
    assert!(gateway.try_recv().is_err(), "nothing written of what was heard");

    heard(&accounts, Heard::Lost, cx);
    accounts.read_with(cx, |accounts, _| assert!(claude(accounts).is_empty()));
}

/// An account added while the pool gives none, with no account in use or one named that it
/// hasn't, is the one in use from the batch that adds it, so every device runs as it at once; one
/// added beside the account in use leaves it in use.
#[gpui_kit::test]
fn an_account_added_while_the_pool_gives_none_is_the_one_in_use(cx: &mut TestAppContext) {
    let accounts = on(cx);
    let (ana, dee) = (email("ana@example.com"), email("dee@example.com"));
    let anas = Write::account(&ana, Some(&token("ana@example.com")));
    let named_gone = Write::in_use(Some(&email("carl@example.com")));
    for (case, records, in_use) in [
        ("none in use", vec![anas.clone()], Some(&dee)),
        ("one in use the pool hasn't", vec![anas.clone(), named_gone], Some(&dee)),
        ("ana's in use", vec![anas, Write::in_use(Some(&ana))], None),
    ] {
        let gateway = pool_on(&accounts, &records, cx);
        let adding = accounts.read_with(cx, |accounts, _| {
            accounts.add(&dee, &token("dee@example.com"))
        });
        assert!(adding.is_ok(), "{case}: refused");
        let written = given_back(&accounts, &gateway, cx);
        drop(adding);
        let deed = Write::account(&dee, None).key;
        let added = (written.first()).is_some_and(|write| write.key == deed);
        assert!(added, "{case}: {written:?}");
        let chosen: Vec<_> = (written.iter())
            .filter(|write| write.key.kind == ACCOUNT_IN_USE)
            .collect();
        let expected: Vec<_> = in_use.map(|email| Write::in_use(Some(email))).into_iter().collect();
        assert_eq!(chosen, expected.iter().collect::<Vec<_>>(), "{case}");
    }
}
