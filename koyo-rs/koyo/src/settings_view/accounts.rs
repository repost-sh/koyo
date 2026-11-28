//! Settings → Accounts (`docs/claude-accounts.md` 1, 5, 6): Claude Code account management and
//! auto-switch, plus manual Google Antigravity profiles and opt-in passive `statusLine` quota
//! tracking. Nothing here is reachable by `settings_set` or any agent's tool: only the person
//! changes how their accounts are managed.

use gpui_kit::{App, SharedString};
use koyo_accounts::autoswitch::{THRESHOLD_MAX, THRESHOLD_MIN};

use super::components::{MenuButton, PillButton, SettingRow, SettingsSection};
use super::native_switch::NativeSwitch;
use crate::accounts::{self, Accounts, GoogleAccount, Job, Provider, Row, words};
use crate::settings::{self, ProjectScript, SetAccountsThreshold, checked_menu};
use crate::toggle::Toggle;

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
            .description(
                "Koyo keeps your Claude Code logins and makes one of them the Mac's login, so \
                 every Claude Code on the Mac follows: Koyo's chats and terminals, other \
                 terminals, VS Code. Off, Koyo never reads or changes the login. Turn it off if \
                 claude-swap or another tool manages your accounts: two managers on one login \
                 fight over its refresh token.",
            )
            .control(NativeSwitch::new(
                "accounts-manage",
                |settings| settings.accounts.manage,
                |settings, on| settings.accounts.manage = on,
            )),
    )
}

/// A Claude account's row: where it stands, Hold Out or Put Back, and Remove.
fn account(row: &Row) -> SettingRow {
    let (held, removed, disabled) = (row.slot(), row.slot(), row.disabled);
    SettingRow::new(row.email.clone())
        .description(row.under())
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
            format!(
                "{mac}Keeps the Mac's Claude Code login as an account. To add another, sign in \
                 to it with Claude Code (/login), then add it here."
            )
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

/// Auto-switch and its threshold (Claude accounts only).
fn auto_switch(cx: &App) -> SettingsSection {
    let wanted = &settings::get(cx).accounts;
    let threshold = wanted.threshold();
    SettingsSection::new("Auto-switch")
        .row(
            SettingRow::new("Auto-switch")
                .description(
                    "Applies to Claude accounts only. When the Mac's login reaches the threshold \
                     on any window, or its limit, Koyo moves it to the Claude account whose \
                     weekly limit resets soonest, waiting 5 minutes between switches and skipping \
                     accounts held out.",
                )
                .control(NativeSwitch::new(
                    "accounts-auto-switch",
                    |settings| settings.accounts.auto_switch,
                    |settings, on| settings.accounts.auto_switch = on,
                )),
        )
        .row(
            SettingRow::new("Threshold")
                .description("The usage at which auto-switch moves on.")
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

/// Manual Google Antigravity profiles and opt-in passive `statusLine` quota tracking.
fn google_section(cx: &App) -> SettingsSection {
    let saved = accounts::google_accounts(cx);
    let statusline_on = accounts::statusline_enabled(cx);
    let statusline_note = accounts::google_said(cx).map_or_else(
        || {
            "Configures `agy`'s official `statusLine` hook with `stack_with_default: \
             true` so `koyo antigravity-statusline` passively caches quota bars without \
             calling private endpoints. Turning this off restores any prior status line."
                .to_owned()
        },
        str::to_owned,
    );
    SettingsSection::new("Google Antigravity accounts")
        .rows(saved.iter().map(google_row))
        .row(
            SettingRow::new("Add Google Account")
                .description(
                    "Creates an isolated Antigravity profile and signs in through `agy acp \
                     --login`. Switching Google profiles is always manual; Koyo never reads \
                     Google tokens or auto-rotates Google accounts.",
                )
                .control(
                    PillButton::new("accounts-google-add", "Add Google Account").on_click(
                        |_, _, cx| add_google_account(cx),
                    ),
                ),
        )
        .row(
            SettingRow::new("Track quota via Antigravity CLI status line")
                .description(statusline_note)
                .control(Toggle::new(
                    "accounts-google-statusline",
                    statusline_on,
                    |on, cx| {
                        accounts::accounts(cx).update(cx, |accounts, cx| {
                            accounts.set_statusline_enabled(on, cx);
                        });
                    },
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
            let worktree = shell
                .workspace
                .branch()
                .map(|unit| unit.worktree.path.clone());
            if let Some(worktree) = worktree {
                let script = ProjectScript {
                    name: "Antigravity Sign In".to_owned(),
                    command: command.clone(),
                };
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
