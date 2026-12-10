//! Settings → Accounts: the pool's Claude accounts, and manual Google Antigravity profiles with
//! opt-in passive `statusLine` quota tracking. A Claude account's row says until when its token
//! serves, its dot lit while it's the account in use, as the panel's is; its ⋯ menu has Replace
//! Token and Remove. Add Account asks for the account's email, then its token, which `claude
//! setup-token` prints signed in as it: Koyo can't learn the email from a token. Nothing here is
//! reachable by `settings_set` or any agent's tool: only the person changes their accounts.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{Action, App, SharedString, Window};
use koyo_accounts::pool::{Email, SetupToken};

use super::components::{MenuButton, PillButton, SettingRow, SettingsSection};
use super::field_dialog::{self, Field};
use super::native_switch::NativeSwitch;
use crate::accounts::{self, Accounts, GoogleAccount, words};
use crate::settings::ProjectScript;
use crate::theme;

/// Asks for a new token for the account, from its menu.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct ReplaceAccountToken(pub Email);

/// Asks whether to remove the account, from its menu.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct RemoveAccount(pub Email);

/// What the token's field says under its heading.
const TOKEN_NOTE: &str = "Run claude setup-token as this account and paste the token.";

pub fn sections(cx: &App) -> Vec<SettingsSection> {
    vec![claude(cx), google_section(cx)]
}

/// The pool's Claude accounts, by email, and Add Account.
fn claude(cx: &App) -> SettingsSection {
    let accounts = accounts::accounts(cx).read(cx);
    let p = theme::palette(cx);
    let rows = (accounts.pool().into_iter()).flat_map(|pool| {
        (pool.accounts.iter()).map(move |(email, token)| {
            let in_use = pool.in_use.as_ref() == Some(email);
            SettingRow::new(email.to_string())
                .mark(accounts::dot(in_use, p))
                .description(format!("Until {}", words::day(token.expires_at())))
                .control(MenuButton::glyph(
                    SharedString::from(format!("accounts-more-{email}")),
                    IconName::Ellipsis,
                    {
                        let email = email.clone();
                        move |_| more(&email)
                    },
                ))
        })
    });
    SettingsSection::new("Claude accounts")
        .rows(rows.collect::<Vec<_>>())
        .row(
            SettingRow::new("Add Account").control(
                PillButton::new("accounts-add", "Add Account")
                    .on_click(|_, window, cx| add_account(window, cx)),
            ),
        )
}

/// What can be done with `email`'s account, as its ⋯ menu lists it.
fn more_items(email: &Email) -> [(&'static str, Box<dyn Action>); 2] {
    [
        ("Replace Token", Box::new(ReplaceAccountToken(email.clone()))),
        ("Remove", Box::new(RemoveAccount(email.clone()))),
    ]
}

fn more(email: &Email) -> NativeMenu {
    (more_items(email).into_iter()).fold(NativeMenu::new(), |menu, (label, action)| {
        menu.menu(label, action)
    })
}

/// The field asking for an account's token, kept by `keep`.
fn token_field(
    title: SharedString,
    keeps: &'static str,
    keep: impl Fn(&Accounts, &SetupToken) -> Result<(), SharedString> + 'static,
) -> Field {
    Field {
        ids: ["accounts-token-cancel", "accounts-token-keep"],
        title,
        note: TOKEN_NOTE.into(),
        placeholder: Some("Token"),
        value: String::new(),
        secret: true,
        keeps,
        save: Box::new(move |typed, cx| {
            let token = SetupToken::new(typed, accounts::now())
                .map_err(|why| SharedString::from(why.to_string()))?;
            keep(accounts::accounts(cx).read(cx), &token)
        }),
    }
}

/// Asks over `window` for a new account's email, then its token, and adds it for every device.
pub fn add_account(window: &mut Window, cx: &mut App) {
    field_dialog::ask(adding(), window, cx);
}

/// The fields asking for a new account's email, then its token, which add it once both are
/// kept.
fn adding() -> Vec<Field> {
    let typed: Rc<RefCell<Option<Email>>> = Rc::default();
    let named = Rc::clone(&typed);
    let email = Field {
        ids: ["accounts-email-cancel", "accounts-email-next"],
        title: "Add Account".into(),
        note: "The email the account signs in with.".into(),
        placeholder: Some("name@example.com"),
        value: String::new(),
        secret: false,
        keeps: "Next",
        save: Box::new(move |typed, cx| {
            let email = Email::new(typed).map_err(|why| SharedString::from(why.to_string()))?;
            accounts::accounts(cx).read(cx).addable(&email)?;
            *named.borrow_mut() = Some(email);
            Ok(())
        }),
    };
    let token = token_field("Add Account".into(), "Add", move |accounts, token| {
        let email = typed.borrow().clone();
        email.map_or(Ok(()), |email| accounts.add(&email, token))
    });
    vec![email, token]
}

/// Asks over `window` for a new token for `email`'s account, which every device runs it on.
pub fn replace_token(email: &Email, window: &mut Window, cx: &mut App) {
    field_dialog::open(replacing(email), window, cx);
}

/// The field asking for a new token for `email`'s account.
fn replacing(email: &Email) -> Field {
    let title = format!("Replace Token for {email}").into();
    let email = email.clone();
    token_field(title, "Replace", move |accounts, token| {
        accounts.replace(&email, token);
        Ok(())
    })
}

/// Manual Google Antigravity profiles and passive `statusLine` quota tracking.
fn google_section(cx: &App) -> SettingsSection {
    let saved = accounts::google_accounts(cx);
    let statusline_note = accounts::google_said(cx).map_or_else(
        || "Reads Antigravity's quota from its status line.".to_owned(),
        str::to_owned,
    );
    SettingsSection::new("Google Antigravity accounts")
        .rows(saved.iter().map(google_row))
        .row(
            SettingRow::new("Add Google Account")
                .description("Signs in to a new Antigravity profile.")
                .control(
                    PillButton::new("accounts-google-add", "Add Google Account").on_click(
                        |_, _, cx| cx.defer(add_google_account),
                    ),
                ),
        )
        .row(
            SettingRow::new("Track quota via Antigravity CLI status line")
                .description(statusline_note)
                .control(NativeSwitch::new(
                    "accounts-google-statusline",
                    |settings| settings.accounts.track_google_quota,
                    |settings, on| settings.accounts.track_google_quota = on,
                )),
        )
}

fn google_row(account: &GoogleAccount) -> SettingRow {
    let row = SettingRow::new(account.display_name().to_owned()).description(account.subtitle());
    let row = if account.active {
        row
    } else {
        let switch_id = account.id.clone();
        row.control(
            PillButton::new(
                SharedString::from(format!("accounts-google-active-{}", account.id)),
                "Set Active",
            )
            .on_click(move |_, _, cx| {
                accounts::accounts(cx)
                    .update(cx, |accounts, cx| accounts.switch_google(&switch_id, cx));
            }),
        )
    };
    if account.is_system() {
        row
    } else {
        let remove_id = account.id.clone();
        row.control(
            PillButton::new(
                SharedString::from(format!("accounts-google-remove-{}", account.id)),
                "Remove",
            )
            .on_click(move |_, _, cx| {
                accounts::accounts(cx)
                    .update(cx, |accounts, cx| accounts.remove_google(&remove_id, cx));
            }),
        )
    }
}

fn add_google_account(cx: &mut App) {
    let added = accounts::accounts(cx).update(cx, Accounts::add_google_account);
    let Some((_, dir)) = added else {
        return;
    };
    let command = accounts::google_login_command(&dir);
    let mut launched = false;
    if let Some((_, shell)) = crate::control::main_shell(cx) {
        shell.update(cx, |shell, cx| {
            let worktree = (shell.workspace.branch())
                .and_then(|unit| unit.local())
                .map(std::path::Path::to_path_buf);
            if let Some(worktree) = worktree {
                let script = ProjectScript {
                    name: "Antigravity Sign In".to_owned(),
                    command: command.clone(),
                };
                shell.close_settings(cx);
                shell.run_script(worktree, &script, cx);
                launched = true;
            }
        });
    }
    if !launched {
        accounts::accounts(cx).update(cx, |accounts, cx| {
            accounts.say_google(Some(format!("Run in a terminal to sign in: {command}")), cx);
        });
    }
}

#[cfg(test)]
mod tests;
