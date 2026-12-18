//! Settings → Accounts: the pool's Claude accounts, and manual Google Antigravity profiles with
//! opt-in passive `statusLine` quota tracking. A Claude account's row says until when its token
//! serves, its dot lit while it's the account in use, as the panel's is, and a click on another
//! account's row makes it the account in use, as one on the panel's does; its ⋯ menu has Replace
//! Token and Remove. Add Account asks for the account's email, then has `claude setup-token` sign
//! in as it and print its token, in a sheet with the token's field under the terminal
//! (`setup_token`): Koyo can't learn the email from a token. Replace Token runs the same for an
//! account of the pool. Each waits for the gateway to take what it wrote, and says so when it
//! didn't. Nothing here is reachable by `settings_set` or any agent's tool: only the person
//! changes their accounts.

mod setup_token;

use gpui_kit::assets::IconName;
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{Action, App, SharedString, Window};
use koyo_accounts::pool::Email;

use super::components::{MenuButton, PillButton, SettingRow, SettingsSection};
use super::field_dialog::{self, Field, Kept};
use super::native_switch::NativeSwitch;
use crate::accounts::{self, Accounts, GoogleAccount, words};
use crate::settings::ProjectScript;
use crate::shell::Shared;
use crate::theme;
use setup_token::Asks;

/// Asks for a new token for the account, from its menu.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct ReplaceAccountToken(pub Email);

/// Asks whether to remove the account, from its menu.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct RemoveAccount(pub Email);

pub fn sections(cx: &App) -> Vec<SettingsSection> {
    vec![claude(cx), google_section(cx)]
}

/// The pool's Claude accounts, by email, and Add Account. A click on the row of an account not
/// in use makes it the one in use, as a click on its row in the panel does (`Accounts::pick`).
fn claude(cx: &App) -> SettingsSection {
    let accounts = accounts::accounts(cx).read(cx);
    let p = theme::palette(cx);
    let rows = (accounts.pool().into_iter()).flat_map(|pool| {
        (pool.accounts.iter()).map(move |(email, token)| {
            let in_use = pool.in_use.as_ref() == Some(email);
            let row = SettingRow::new(email.to_string())
                .mark(accounts::dot(in_use, p))
                .description(format!("Until {}", words::day(token.expires_at())))
                .control(MenuButton::glyph(
                    SharedString::from(format!("accounts-more-{email}")),
                    IconName::Ellipsis,
                    {
                        let email = email.clone();
                        move |_| more(&email)
                    },
                ));
            if in_use {
                return row;
            }
            let picked = accounts::row(email, token, pool.usage.get(email), in_use);
            let id = SharedString::from(format!("accounts-pick-{email}"));
            row.on_click(id, move |_, window, cx| {
                let over = window.window_handle();
                accounts::accounts(cx).update(cx, |accounts, cx| accounts.pick(&picked, over, cx));
            })
        })
    });
    SettingsSection::new("Claude accounts")
        .rows(rows.collect::<Vec<_>>())
        .row(
            SettingRow::new("Add Account").control(
                PillButton::new("accounts-add", "Add")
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

/// Asks over `window` for a new account's email, then has `claude setup-token` print its token,
/// which adds it for every device.
pub fn add_account(window: &mut Window, cx: &mut App) {
    field_dialog::open(adding(), window, cx);
}

/// The field asking for a new account's email, whose keeping opens the sheet that gets its token,
/// which adds it.
fn adding() -> Field {
    Field {
        ids: ["accounts-email-cancel", "accounts-email-next"],
        title: "Add Account".into(),
        note: "The email the account signs in with.".into(),
        placeholder: Some("name@example.com"),
        value: String::new(),
        secret: false,
        keeps: "Next",
        save: Box::new(|typed, cx| {
            let email = Email::new(typed).map_err(|why| SharedString::from(why.to_string()))?;
            accounts::accounts(cx).read(cx).addable(&email)?;
            Ok(Kept::Opens(Box::new(move |window, cx| {
                setup_token::open(Asks::Adding(email), window, cx);
            })))
        }),
    }
}

/// Has `claude setup-token` print a new token for `email`'s account, in a sheet over `window`,
/// which every device runs it on.
pub fn replace_token(email: &Email, window: &mut Window, cx: &mut App) {
    setup_token::open(Asks::Replacing(email.clone()), window, cx);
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
            let worktree = (shell.shared.read(cx).workspace)
                .branch(shell.win)
                .and_then(|unit| unit.local())
                .map(std::path::Path::to_path_buf);
            if let Some(worktree) = worktree {
                let script = ProjectScript {
                    name: "Antigravity Sign In".to_owned(),
                    command: command.clone(),
                };
                shell.shared.update(cx, Shared::close_settings);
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
