//! Settings → Accounts on a pool keeping ana's and bob's accounts, ana's in use, its gateway
//! standing in as the accounts' tests have it: an account's ⋯ menu, Replace Token and Remove;
//! and Add Account, which asks for the email, then the token for it. Each waits for the gateway
//! to take what it wrote, and says so when it didn't.

use futures::executor::block_on;
use gpui_kit::{SharedString, TestAppContext, VisualTestContext, point, px};
use koyo_accounts::pool::{Email, SetupToken};
use koyo_gateway_control::kinds::{ACCOUNT, USAGE};

use super::{RemoveAccount, ReplaceAccountToken, adding, more_items, replacing};
use crate::accounts::tests::pool::{given_back, refused};
use crate::accounts::tests::{on, two_in_pool};
use crate::modal;
use crate::settings_view::field_dialog::{Field, FieldDialog, Kept};
use crate::test_support::shell_on;

fn ana() -> Email {
    Email::new("ana@example.com").unwrap()
}

/// The accounts shown, each email with whether it's in use.
fn shown(cx: &mut TestAppContext) -> Vec<(String, bool)> {
    cx.read(|cx| {
        let rows = crate::accounts::view(cx).rows.iter();
        rows.map(|row| (row.email.to_string(), row.in_use)).collect()
    })
}

/// What `written` writes: each record's kind and name, and whether it's kept or removed.
fn writes(written: &[koyo_accounts::pool::Write]) -> Vec<(String, String, bool)> {
    (written.iter())
        .map(|write| {
            let kind = write.key.kind.to_string();
            (kind, write.key.name.as_str().to_owned(), write.value.is_some())
        })
        .collect()
}

#[gpui_kit::test]
fn an_accounts_menu_offers_replace_token_and_remove(cx: &mut TestAppContext) {
    let items = more_items(&ana());
    let labels: Vec<&str> = items.iter().map(|(label, _)| *label).collect();
    assert_eq!(labels, ["Replace Token", "Remove"]);
    let replace = items[0].1.as_any().downcast_ref::<ReplaceAccountToken>();
    assert_eq!(replace, Some(&ReplaceAccountToken(ana())));
    let remove = items[1].1.as_any().downcast_ref::<RemoveAccount>();
    assert_eq!(remove, Some(&RemoveAccount(ana())));

    let (window, _, _) = shell_on("accounts-menu", cx);
    two_in_pool(cx);
    cx.dispatch_action(window, ReplaceAccountToken(ana()));
    cx.run_until_parked();
    assert!(cx.read(modal::current::<FieldDialog>).is_some(), "Replace Token asks for it");
}

/// What keeping `typed` in `field` comes to: refused, saying why, or what it started.
fn kept(field: &Field, typed: &str, cx: &mut TestAppContext) -> Result<Kept, SharedString> {
    cx.update(|cx| (field.save)(typed, cx))
}

/// What keeping `typed` in `field` started, which keeps a token.
fn started(field: &Field, typed: &str, cx: &mut TestAppContext) -> Kept {
    let started = kept(field, typed, cx);
    assert!(matches!(started, Ok(Kept::Once(_))), "{typed} started nothing");
    started.unwrap()
}

/// What `keeping` came to.
fn came_to(keeping: Kept) -> Result<(), SharedString> {
    let Kept::Once(done) = keeping else {
        panic!("nothing was started");
    };
    block_on(done)
}

#[gpui_kit::test]
fn replace_token_rewrites_the_accounts_record_and_says_when_it_wasnt(cx: &mut TestAppContext) {
    on(cx);
    let (accounts, gateway) = two_in_pool(cx);
    let field = replacing(&ana());
    assert_eq!((field.title.as_ref(), field.secret), ("Replace Token for ana@example.com", true));
    let Err(refusal) = kept(&field, "sk-ant-api03-a-key", cx) else {
        panic!("an API key was kept");
    };
    assert!(refusal.starts_with("That isn't a token claude setup-token prints"), "{refusal}");

    let keeping = started(&field, "sk-ant-oat01-ana-anew", cx);
    let written = refused(&gateway, "The gateway didn't take it: gone.", cx);
    assert_eq!(writes(&written), [(ACCOUNT.to_string(), "ana@example.com".to_owned(), true)]);
    assert_eq!(came_to(keeping), Err("The gateway didn't take it: gone.".into()));

    let keeping = started(&field, "sk-ant-oat01-ana-anew", cx);
    let written = given_back(&accounts, &gateway, cx);
    assert_eq!(came_to(keeping), Ok(()));
    let token = SetupToken::decode(written[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(token.secret(), "sk-ant-oat01-ana-anew");
}

#[gpui_kit::test]
fn remove_asks_first_then_removes_the_account_and_its_reading(cx: &mut TestAppContext) {
    let (window, _, _) = shell_on("accounts-remove", cx);
    let (accounts, gateway) = two_in_pool(cx);
    cx.dispatch_action(window, RemoveAccount(ana()));
    cx.run_until_parked();
    assert!(given_back(&accounts, &gateway, cx).is_empty(), "nothing until it's confirmed");

    let over = cx.read(modal::window).expect("the question");
    let asked = &mut VisualTestContext::from_window(over, cx);
    asked.run_until_parked();
    let footer = asked.debug_bounds("dialog-footer").expect("its buttons");
    let remove = point(footer.right() - px(16.), footer.center().y);
    asked.simulate_click(remove, gpui_kit::Modifiers::none());
    asked.run_until_parked();
    let written = refused(&gateway, "The gateway didn't take it: gone.", cx);
    let ana = "ana@example.com".to_owned();
    let removed = [(ACCOUNT.to_string(), ana.clone(), false), (USAGE.to_string(), ana, false)];
    assert_eq!(writes(&written), removed, "the account in use left as it was");
    assert_eq!(cx.read(modal::window), Some(over), "the question stays, saying why");
    assert_eq!(shown(cx).len(), 2, "nothing removed");

    let asked = &mut VisualTestContext::from_window(over, cx);
    asked.simulate_click(remove, gpui_kit::Modifiers::none());
    asked.run_until_parked();
    assert_eq!(writes(&given_back(&accounts, &gateway, cx)), removed);
    assert!(cx.read(modal::window).is_none(), "the question went");
    let rows = shown(cx);
    assert_eq!(rows, [("bob@example.com".to_owned(), false)]);
}

#[gpui_kit::test]
fn add_account_asks_for_the_email_then_the_token_for_it_and_records_the_account(
    cx: &mut TestAppContext,
) {
    on(cx);
    let (accounts, gateway) = two_in_pool(cx);
    let email = adding();
    let asked = (email.title.to_string(), email.note.to_string(), email.secret);
    let email_note = "The email the account signs in with.";
    assert_eq!(asked, ("Add Account".into(), email_note.into(), false));
    let refusal = |typed: &str, cx: &mut TestAppContext| match kept(&email, typed, cx) {
        Err(why) => why.to_string(),
        Ok(_) => panic!("{typed} was kept"),
    };
    assert_eq!(refusal("dee", cx), "That isn't an email.");
    assert_eq!(refusal("Bob@Example.com", cx), "That account is added already.");
    let Ok(Kept::Next(token)) = kept(&email, " Dee@Example.com ", cx) else {
        panic!("no token asked for");
    };
    let asked = (token.title.to_string(), token.note.to_string(), token.secret);
    let token_note = "Run claude setup-token as this account and paste the token.";
    assert_eq!(asked, ("Add Account".into(), token_note.into(), true));

    let keeping = started(&token, "sk-ant-oat01-dee-stand-in", cx);
    let written = given_back(&accounts, &gateway, cx);
    assert_eq!(came_to(keeping), Ok(()));
    assert_eq!(writes(&written), [(ACCOUNT.to_string(), "dee@example.com".to_owned(), true)]);
    let kept = SetupToken::decode(written[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(kept.secret(), "sk-ant-oat01-dee-stand-in");
    let emails: Vec<_> = shown(cx).into_iter().map(|(email, _)| email).collect();
    assert_eq!(emails, ["ana@example.com", "bob@example.com", "dee@example.com"]);
}
