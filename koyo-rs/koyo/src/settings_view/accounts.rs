//! Settings → Accounts: Claude Code account management, each account's token for hosts and
//! auto-switch, plus manual Google Antigravity profiles and opt-in passive `statusLine` quota
//! tracking. Nothing here is reachable by `settings_set` or any agent's tool: only the person
//! changes how their accounts are managed.

use gpui_kit::{App, SharedString};
use koyo_accounts::autoswitch::{THRESHOLD_MAX, THRESHOLD_MIN};
use koyo_accounts::pool::HostToken;

use super::components::{MenuButton, PillButton, SettingRow, SettingsSection};
use super::field_dialog::{self, Field};
use super::native_switch::NativeSwitch;
use crate::accounts::{self, Accounts, GoogleAccount, Job, Provider, Row, words};
use crate::settings::{self, ProjectScript, SetAccountsThreshold, checked_menu};

/// The thresholds the menu offers, the range's ends among them.
const THRESHOLDS: [f64; 11] = [
    THRESHOLD_MIN,
    60.,
    70.,
    75.,
    80.,
    85.,
    90.,
    95.,
    97.,
    99.,
    THRESHOLD_MAX,
];

pub fn sections(cx: &App) -> Vec<SettingsSection> {
    let mut sections = vec![managing()];
    if settings::get(cx).accounts.manage {
        sections.push(kept(cx));
        sections.push(auto_switch(cx));
    }
    sections.push(google_section(cx));
    sections
}

fn managing() -> SettingsSection {
    SettingsSection::new("Claude accounts").row(
        SettingRow::new("Manage Claude accounts")
            .description("Keeps your Claude Code logins and switches the Mac's between them.")
            .control(NativeSwitch::new(
                "accounts-manage",
                |settings| settings.accounts.manage,
                |settings, on| settings.accounts.manage = on,
            )),
    )
}

/// A Claude account's row: where it stands and its token for hosts, Give or Replace Token for
/// one the pool knows, and for one this Mac keeps, Hold Out or Put Back, and Remove.
fn account(row: &Row) -> SettingRow {
    let mut shown = SettingRow::new(row.email.clone()).description(row.under());
    if let Some(name) = row.key.as_ref().map(koyo_accounts::pool::AccountKey::name) {
        let given = row.pool.as_ref().is_some_and(|pool| pool.token.is_some());
        let email = row.email.clone();
        shown = shown.control(
            PillButton::new(
                SharedString::from(format!("accounts-token-{}", row.email)),
                if given { "Replace Token" } else { "Give Token" },
            )
            .on_click(move |_, window, cx| ask_token(name.clone(), &email, given, window, cx)),
        );
    }
    if !row.kept() {
        return shown;
    }
    let (held, removed, disabled) = (row.slot(), row.slot(), row.disabled);
    shown
        .control(
            PillButton::new(
                SharedString::from(format!("accounts-hold-{}", row.number)),
                if disabled { "Put Back" } else { "Hold Out" },
            )
            .on_click(move |_, _, cx| {
                let job = Job::Hold(held.clone(), !disabled);
                accounts::accounts(cx).update(cx, |accounts, cx| accounts.ask(job, cx));
            }),
        )
        .control(
            PillButton::new(
                SharedString::from(format!("accounts-remove-{}", row.number)),
                "Remove",
            )
            .on_click(move |_, window, cx| accounts::ask_remove(removed.clone(), window, cx)),
        )
}

/// The Claude accounts Koyo keeps, and Add Current Login.
fn kept(cx: &App) -> SettingsSection {
    let view = accounts::view(cx);
    let said = (view.said.clone())
        .or_else(|| view.doing.clone())
        .unwrap_or_else(|| {
            let mac = words::mac_login(view).map_or_else(String::new, |said| said + " ");
            format!("{mac}To add another, /login to it in Claude Code first.")
        });
    let claude_rows = view.rows_for(Provider::Anthropic).map(account);
    SettingsSection::new("Accounts")
        .rows(claude_rows)
        .row(
            SettingRow::new("Add the current login")
                .description(said)
                .disabled(view.doing.is_some())
                .control(
                    PillButton::new("accounts-add", "Add Current Login")
                        .disabled(view.doing.is_some())
                        .on_click(|_, _, cx| {
                            let accounts = accounts::accounts(cx);
                            accounts.update(cx, |accounts, cx| accounts.ask(Job::Add, cx));
                        }),
                ),
        )
}

/// Asks for the token of the account the pool knows as `name`, `email`'s, and gives it. When the
/// account has one, `given`, saving the field empty removes it.
fn ask_token(name: String, email: &str, given: bool, window: &mut gpui_kit::Window, cx: &mut App) {
    let field = Field {
        ids: ["accounts-token-cancel", "accounts-token-save"],
        title: "Token for hosts",
        note: words::token_note(email, given).into(),
        placeholder: Some("sk-ant-oat01-…"),
        value: String::new(),
        secret: true,
        save: Box::new(move |pasted, cx| {
            let token = if given && pasted.trim().is_empty() {
                None
            } else {
                let token = HostToken::new(pasted, accounts::now());
                Some(token.map_err(|refused| SharedString::from(refused.to_string()))?)
            };
            accounts::accounts(cx).read(cx).give_token(&name, token);
            Ok(())
        }),
    };
    field_dialog::open(field, window, cx);
}

/// Auto-switch and its threshold (Claude accounts only).
fn auto_switch(cx: &App) -> SettingsSection {
    let wanted = &settings::get(cx).accounts;
    let threshold = wanted.threshold();
    SettingsSection::new("Auto-switch")
        .row(
            SettingRow::new("Auto-switch")
                .description(
                    "At the threshold, moves the Mac's login to the account resetting soonest.",
                )
                .control(NativeSwitch::new(
                    "accounts-auto-switch",
                    |settings| settings.accounts.auto_switch,
                    |settings, on| settings.accounts.auto_switch = on,
                )),
        )
        .row(
            SettingRow::new("Threshold")
                .disabled(!wanted.auto_switch)
                .control(MenuButton::new(
                    "accounts-threshold",
                    words::threshold(threshold),
                    move |_| {
                        checked_menu(THRESHOLDS, threshold, words::threshold, |choice| {
                            Box::new(SetAccountsThreshold(choice))
                        })
                    },
                )),
        )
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
