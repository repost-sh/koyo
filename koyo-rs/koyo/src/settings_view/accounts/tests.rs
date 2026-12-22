//! Settings → Accounts on a pool keeping ana's and bob's accounts, ana's in use, its gateway
//! standing in as the accounts' tests have it: an account's ⋯ menu, Replace Token and Remove; a
//! click on an account's row, which makes it the one in use; and Add Account, which asks for the
//! email, then runs `claude setup-token` in a terminal of a stand-in daemon, given none of the
//! account in use, the token's field under it. Each waits for the gateway to take what it wrote,
//! and says so when it didn't; a token kept, the terminal ends at its daemon and the sheet says so.

use std::path::Path;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, SharedString, TestAppContext, VisualTestContext,
    Window, point, px,
};
use koyo_accounts::pool::{Email, SetupToken};
use koyo_gateway_control::kinds::{ACCOUNT, ACCOUNT_IN_USE, USAGE};
use koyo_term::TermClient;
use koyo_term_control::{Account, OpenRequest, Place, Program};
use koyo_term_session::test_host::Host;

use super::setup_token::TokenSheet;
use super::{RemoveAccount, ReplaceAccountToken, adding, more_items};
use crate::accounts::tests::pool::{given_back, refused};
use crate::accounts::tests::two_in_pool;
use crate::modal;
use crate::navigation::SettingsPage;
use crate::settings_view::field_dialog::{Field, Kept};
use crate::test_support::{draw, shell_on};
use crate::workspace_service::stand_in::until;

/// What `claude setup-token` prints once the person signed in, as the stand-in daemon's terminal
/// prints it.
const PRINTED: &str = "Long-lived authentication token created\r\n\
                       Your OAuth token (valid for 1 year):\r\n\r\n\
                       sk-ant-oat01-dee-printed\r\n\r\n\
                       Store this token securely. You won't be able to see it again.\r\n\r\n\
                       Use this token by setting: export CLAUDE_CODE_OAUTH_TOKEN=<token>\r\n";

fn ana() -> Email {
    Email::new("ana@example.com").unwrap()
}

/// The accounts shown, each email with whether it's in use.
fn shown(cx: &mut TestAppContext) -> Vec<(String, bool)> {
    cx.read(|cx| {
        let rows = crate::accounts::accounts(cx).read(cx).shown().rows.iter();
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
    let sheet = cx.read(modal::current::<TokenSheet>).expect("Replace Token asks");
    let title = cx.read(|cx| sheet.read(cx).asks.title());
    assert_eq!(title, "Replace Token for ana@example.com");
}

/// What keeping `typed` in `field` comes to: refused, saying why, or what it started.
fn kept(field: &Field, typed: &str, cx: &mut TestAppContext) -> Result<Kept, SharedString> {
    cx.update(|cx| (field.save)(typed, cx))
}

/// The token sheet `opens` opens over `window`, its terminal opened with a stand-in daemon whose
/// terminal printed what `claude setup-token` prints, in `home`: the sheet, the window it's in,
/// the daemon, and the open the daemon was asked.
fn running(
    opens: impl FnOnce(&mut Window, &mut App),
    window: AnyWindowHandle,
    home: &Path,
    cx: &mut TestAppContext,
) -> (Entity<TokenSheet>, AnyWindowHandle, Host, OpenRequest) {
    (cx.update_window(window, |_, window, cx| opens(window, cx))).unwrap();
    cx.run_until_parked();
    let sheet = cx.read(modal::current::<TokenSheet>).expect("the token's sheet");
    let over = cx.read(modal::window).expect("its window");
    let (daemon, _) = Host::new(PRINTED);
    let client = TermClient::over(daemon.connector(), "1.0.0");
    let home = home.to_path_buf();
    (cx.update_window(over, |_, window, cx| {
        sheet.update(cx, |sheet, cx| sheet.show(client, home, window, cx));
    }))
    .unwrap();
    let opens = daemon.opens();
    until(cx, "the open at its daemon", |_| !opens.is_empty());
    let request = opens.recv().unwrap();
    until(cx, "its terminal open", |_| daemon.terminals().len() == 1);
    (sheet, over, daemon, request)
}

/// Types `typed` in the sheet's field and keeps it.
fn typed_and_kept(
    sheet: &Entity<TokenSheet>,
    over: AnyWindowHandle,
    typed: &str,
    cx: &mut TestAppContext,
) {
    (cx.update_window(over, |_, window, cx| {
        sheet.update(cx, |sheet, cx| {
            sheet.token.update(cx, |input, cx| input.set_value(typed.to_owned(), window, cx));
            sheet.keep(cx);
        });
    }))
    .unwrap();
    cx.run_until_parked();
}

/// What the sheet says: why what was typed wasn't kept, whether it's keeping it, and whether it
/// was kept.
fn says(sheet: &Entity<TokenSheet>, cx: &TestAppContext) -> (Option<String>, bool, bool) {
    cx.read(|cx| {
        let sheet = sheet.read(cx);
        (sheet.refused.as_ref().map(ToString::to_string), sheet.keeping, sheet.kept)
    })
}

#[gpui_kit::test]
fn replace_token_runs_setup_token_and_rewrites_the_accounts_record_saying_when_it_wasnt(
    cx: &mut TestAppContext,
) {
    let (window, _, home) = shell_on("accounts-replace", cx);
    let (accounts, gateway) = two_in_pool(cx);
    let opens = |window: &mut Window, cx: &mut App| super::replace_token(&ana(), window, cx);
    let (sheet, over, daemon, _) = running(opens, window, &home, cx);

    typed_and_kept(&sheet, over, "sk-ant-api03-a-key", cx);
    let (refusal, _, _) = says(&sheet, cx);
    let refusal = refusal.expect("an API key refused");
    assert!(refusal.starts_with("That isn't a token claude setup-token prints"), "{refusal}");

    typed_and_kept(&sheet, over, "sk-ant-oat01-ana-anew", cx);
    assert_eq!(says(&sheet, cx), (None, true, false), "keeping it");
    let written = refused(&gateway, "The gateway didn't take it: gone.", cx);
    assert_eq!(writes(&written), [(ACCOUNT.to_string(), "ana@example.com".to_owned(), true)]);
    let gone = Some("The gateway didn't take it: gone.".to_owned());
    assert_eq!(says(&sheet, cx), (gone, false, false));
    assert_eq!(daemon.terminals().len(), 1, "the terminal stays while the token isn't kept");

    typed_and_kept(&sheet, over, "sk-ant-oat01-ana-anew", cx);
    let written = given_back(&accounts, &gateway, cx);
    let token = SetupToken::decode(written[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(token.secret(), "sk-ant-oat01-ana-anew");
    assert_eq!(says(&sheet, cx), (None, false, true), "kept");
    until(cx, "its terminal ended at its daemon", |_| daemon.terminals().is_empty());
    let done = cx.read(|cx| sheet.read(cx).asks.done());
    assert_eq!(done, "ana@example.com runs on its new token.");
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
fn add_account_asks_for_the_email_then_runs_setup_token_withholding_the_account_and_adds_it(
    cx: &mut TestAppContext,
) {
    let (window, _, home) = shell_on("accounts-add", cx);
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
    let Ok(Kept::Opens(opens)) = kept(&email, " Dee@Example.com ", cx) else {
        panic!("no sheet for its token");
    };

    let (sheet, over, daemon, request) = running(opens, window, &home, cx);
    let note = cx.read(|cx| sheet.read(cx).asks.note());
    assert!(note.starts_with("Sign in as dee@example.com in the browser"), "{note}");
    assert_eq!(request.program, Some(Program::Line("claude setup-token".to_owned())));
    assert_eq!(request.place, Place::NoWorktree { cwd: home.clone() }, "a terminal no tab adopts");
    assert_eq!(request.account, Account::Withheld, "given none of the account in use");

    typed_and_kept(&sheet, over, "sk-ant-oat01-dee-printed", cx);
    let written = given_back(&accounts, &gateway, cx);
    assert_eq!(writes(&written), [(ACCOUNT.to_string(), "dee@example.com".to_owned(), true)]);
    let token = SetupToken::decode(written[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(token.secret(), "sk-ant-oat01-dee-printed");
    assert_eq!(says(&sheet, cx), (None, false, true), "added");
    until(cx, "its terminal ended at its daemon", |_| daemon.terminals().is_empty());
    let done = cx.read(|cx| sheet.read(cx).asks.done());
    assert_eq!(done, "dee@example.com was added.");
    let emails: Vec<_> = shown(cx).into_iter().map(|(email, _)| email).collect();
    assert_eq!(emails, ["ana@example.com", "bob@example.com", "dee@example.com"]);
}

/// Run Again shows the terminal again in place of the one shown, which ends at its daemon.
#[gpui_kit::test]
fn running_setup_token_again_ends_the_terminal_shown(cx: &mut TestAppContext) {
    let (window, _, home) = shell_on("accounts-again", cx);
    two_in_pool(cx);
    let opens = |window: &mut Window, cx: &mut App| super::replace_token(&ana(), window, cx);
    let (sheet, over, daemon, _) = running(opens, window, &home, cx);
    let first = daemon.opened();
    let client = TermClient::over(daemon.connector(), "1.0.0");
    (cx.update_window(over, |_, window, cx| {
        sheet.update(cx, |sheet, cx| sheet.show(client, home.clone(), window, cx));
    }))
    .unwrap();
    until(cx, "a second terminal opened", |_| daemon.opened().len() == 2);
    until(cx, "the first ended", |_| !daemon.terminals().contains(&first[0]));
    assert_eq!(daemon.terminals().len(), 1, "the second shown");
}

/// A click on bob's row in Settings → Accounts makes his account the one in use, as a click on
/// his row in the panel does; ana's, in use, is no button.
#[gpui_kit::test]
fn a_click_on_an_accounts_row_makes_it_the_one_in_use(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("accounts-pick", cx);
    let (accounts, gateway) = two_in_pool(cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        let page = Some(SettingsPage::Accounts);
        (shell.shared).update(cx, |shared, cx| shared.open_settings_page(by, page, cx));
    });
    draw(window, cx);
    let cx = &mut VisualTestContext::from_window(window, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("accounts-pick-ana@example.com").is_none(), "ana's is no button");
    let bob = cx.debug_bounds("accounts-pick-bob@example.com").expect("bob's row");
    cx.simulate_click(bob.center(), gpui_kit::Modifiers::none());
    cx.run_until_parked();
    let written = given_back(&accounts, &gateway, cx);
    let chosen: Vec<_> = (written.iter())
        .filter(|write| write.key.kind == ACCOUNT_IN_USE)
        .map(|write| write.value.clone())
        .collect();
    assert_eq!(chosen, [Some(b"bob@example.com".to_vec())]);
    let shown_now = shown(cx);
    assert_eq!(shown_now, [("ana@example.com".into(), false), ("bob@example.com".into(), true)]);
}
