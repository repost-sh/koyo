//! Settings → Accounts on a pool keeping ana's and bob's accounts, ana's in use, its gateway
//! standing in as the accounts' tests have it: an account's ⋯ menu, Replace Token and Remove;
//! and Add Account, which asks for the email, then the token.

use gpui_kit::{TestAppContext, VisualTestContext, point, px};
use koyo_accounts::pool::{Email, SetupToken};
use koyo_gateway_control::kinds::{ACCOUNT, ACCOUNT_IN_USE, USAGE};

use super::{RemoveAccount, ReplaceAccountToken, adding, more_items, replacing};
use crate::accounts::tests::pool::given_back;
use crate::accounts::tests::{on, two_in_pool};
use crate::modal;
use crate::settings_view::field_dialog::FieldDialog;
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

#[gpui_kit::test]
fn replace_token_rewrites_the_accounts_record(cx: &mut TestAppContext) {
    on(cx);
    let (accounts, gateway) = two_in_pool(cx);
    let field = replacing(&ana());
    assert_eq!((field.title.as_ref(), field.secret), ("Replace Token for ana@example.com", true));
    let refused = cx.update(|cx| (field.save)("sk-ant-api03-a-key", cx)).unwrap_err();
    assert!(refused.starts_with("That isn't a token claude setup-token prints"), "{refused}");
    cx.update(|cx| (field.save)("sk-ant-oat01-ana-anew", cx)).unwrap();
    cx.run_until_parked();
    let written = given_back(&accounts, &gateway, cx);
    assert_eq!(writes(&written), [(ACCOUNT.to_string(), "ana@example.com".to_owned(), true)]);
    let token = SetupToken::decode(written[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(token.secret(), "sk-ant-oat01-ana-anew");
}

#[gpui_kit::test]
fn remove_asks_first_then_removes_the_account_its_reading_and_its_use(cx: &mut TestAppContext) {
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
    assert!(cx.read(modal::window).is_none(), "the question went");
    let written = given_back(&accounts, &gateway, cx);
    let ana = "ana@example.com".to_owned();
    assert_eq!(
        writes(&written),
        [
            (ACCOUNT.to_string(), ana.clone(), false),
            (USAGE.to_string(), ana, false),
            (ACCOUNT_IN_USE.to_string(), "claude".to_owned(), false),
        ]
    );
    let rows = shown(cx);
    assert_eq!(rows, [("bob@example.com".to_owned(), false)]);
}

#[gpui_kit::test]
fn add_account_asks_for_the_email_then_the_token_and_records_the_account(
    cx: &mut TestAppContext,
) {
    on(cx);
    let (accounts, gateway) = two_in_pool(cx);
    let fields = adding();
    let asked: Vec<_> = (fields.iter())
        .map(|field| (field.title.to_string(), field.note.to_string(), field.secret))
        .collect();
    let token_note = "Run claude setup-token as this account and paste the token.";
    assert_eq!(
        asked,
        [
            ("Add Account".into(), "The email the account signs in with.".into(), false),
            ("Add Account".into(), token_note.into(), true),
        ]
    );
    let (email, token) = (&fields[0], &fields[1]);
    let refused = |typed: &str, cx: &mut TestAppContext| {
        cx.update(|cx| (email.save)(typed, cx)).unwrap_err().to_string()
    };
    assert_eq!(refused("dee", cx), "That isn't an email.");
    assert_eq!(refused("Bob@Example.com", cx), "That account is added already.");
    cx.update(|cx| (email.save)(" Dee@Example.com ", cx)).unwrap();
    cx.update(|cx| (token.save)("sk-ant-oat01-dee-stand-in", cx)).unwrap();
    cx.run_until_parked();

    let written = given_back(&accounts, &gateway, cx);
    assert_eq!(writes(&written), [(ACCOUNT.to_string(), "dee@example.com".to_owned(), true)]);
    let kept = SetupToken::decode(written[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(kept.secret(), "sk-ant-oat01-dee-stand-in");
    let emails: Vec<_> = shown(cx).into_iter().map(|(email, _)| email).collect();
    assert_eq!(emails, ["ana@example.com", "bob@example.com", "dee@example.com"]);
}
