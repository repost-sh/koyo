//! General: how the sidebar opens and how wide it is; whether the pointer puts the person in
//! the pane of a split it comes over; where new worktrees go, which is this machine's host's own
//! setting, and what their branches are named under; how a held arrow key repeats; and what
//! quitting does with the terminals and chats still running. The layout and what's its
//! sidebar's are Appearance's.

use std::path::PathBuf;

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{
    App, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _, Window,
    actions, div, px,
};

use super::components::{MenuButton, PillButton, SettingRow, SettingsSection};
use super::field_dialog::{self, Field, Kept};
use super::native_slider::NativeSlider;
use super::native_switch::NativeSwitch;
use crate::blocking;
use crate::checklist::Mark;
use crate::cut::Cut;
use crate::hosts::{Host, Hosts};
use crate::place::HostId;
use crate::projects::pick_folder;
use crate::settings::{self, BranchPrefix, SetBranchPrefix};
use crate::shell::checklist::{self, Scale};
use crate::theme;
use crate::workspace_service::{self, display_on};

actions!(settings, [EditBranchPrefix]);

/// The speeds a held arrow can repeat at, in rows a second: each a like step faster than the
/// one before, to the eye, and the default among them.
pub(super) const SPEEDS: [f32; 10] = [30., 40., 52., 66., 80., 96., 120., 150., 190., 240.];
/// How long an arrow is held before it repeats, in milliseconds: the longest first, at the
/// left, as macOS has it, and the default among them.
pub(super) const DELAYS: [f32; 8] = [500., 400., 320., 250., 200., 150., 110., 80.];

pub fn sections(cx: &App) -> Vec<SettingsSection> {
    vec![sidebar(cx), panes(), worktrees(cx), keyboard(cx), quitting(cx)]
}

fn panes() -> SettingsSection {
    SettingsSection::new("Panes").row(
        SettingRow::new("Focus follows mouse")
            .description("In a split, moving the pointer over a pane puts you in it, as a click does.")
            .control(NativeSwitch::new(
                "focus-follows-mouse",
                |settings| settings.focus_follows_mouse,
                |settings, on| settings.focus_follows_mouse = on,
            )),
    )
}

fn quitting(cx: &App) -> SettingsSection {
    let choice = settings::get(cx).on_quit;
    SettingsSection::new("Quitting").row(
        SettingRow::new("When you quit with terminals or chats running")
            .description("Kept, they carry on while Koyo is closed. Stopped, they end.")
            .control(MenuButton::new("on-quit", choice.label(), |cx| {
                settings::get(cx).on_quit.menu()
            })),
    )
}

fn sidebar(cx: &App) -> SettingsSection {
    let p = theme::palette(cx);
    let width = settings::get(cx).sidebar_width().round();
    SettingsSection::new("Sidebar")
        .row(
            SettingRow::new("Show sidebar on launch")
                .description("Open the window with the sidebar out. ⌘B slides it in and out.")
                .control(NativeSwitch::new(
                    "sidebar-open-on-launch",
                    |settings| settings.sidebar_open_on_launch,
                    |settings, open| settings.sidebar_open_on_launch = open,
                )),
        )
        .row(
            SettingRow::new("Sidebar width")
                .description("Drag the sidebar's right edge to resize it.")
                .control(
                    div()
                        .text_sm()
                        .text_color(p.muted)
                        .child(format!("{width} pt")),
                )
                .control(
                    PillButton::new("reset-sidebar-width", "Reset")
                        .disabled(width == theme::SIDEBAR_WIDTH)
                        .on_click(|_, _, cx| {
                            settings::update(cx, |settings| {
                                settings.sidebar_width = theme::SIDEBAR_WIDTH;
                            });
                        }),
                ),
        )
}

fn worktrees(cx: &App) -> SettingsSection {
    let p = theme::palette(cx);
    let current = settings::get(cx);
    let facts = workspace_service::facts(&HostId::This, cx);
    let location = facts.map_or_else(
        || checklist::mark(Mark::Working, Scale::Small.mark(), p),
        |facts| display_on(&HostId::This, &facts.worktrees_dir, cx).into_any_element(),
    );
    let chosen = facts.is_some_and(|facts| facts.worktrees_dir_chosen);
    SettingsSection::new("Worktrees")
        .row(
            SettingRow::new("Location")
                .description("New worktrees go here, in a folder for each project.")
                .control(
                    div()
                        .max_w(px(220.))
                        .cut()
                        .text_sm()
                        .text_color(p.muted)
                        .child(location),
                )
                .control(
                    PillButton::new("choose-worktrees-dir", "Choose").on_click(|_, _, cx| {
                        let picked = pick_folder("Use Folder", cx);
                        cx.spawn(async move |cx| {
                            if let Some(folder) = picked.await {
                                cx.update(|cx| put_worktrees_in(Some(folder), cx));
                            }
                        })
                        .detach();
                    }),
                )
                .control(
                    PillButton::new("reset-worktrees-dir", "Reset")
                        .disabled(!chosen)
                        .on_click(|_, _, cx| put_worktrees_in(None, cx)),
                ),
        )
        .row(
            SettingRow::new("Branch prefix")
                .description(
                    "New branches are named <prefix>/<name>. Your GitHub username comes from \
                     git's config or the GitHub CLI.",
                )
                .control(MenuButton::new(
                    "branch-prefix",
                    prefix_label(&current.branch_prefix),
                    |cx| prefix_menu(&settings::get(cx).branch_prefix),
                )),
        )
}

/// Has this machine's host put new worktrees in `folder`, or its default with none, and notes
/// where they go now once it said.
fn put_worktrees_in(folder: Option<PathBuf>, cx: &mut App) {
    let host = HostId::This;
    let Some(session) = Hosts::global(cx).get(&host).and_then(Host::workspace).cloned() else {
        log::warn!("can't set where worktrees go: {}", workspace_service::unreached());
        return;
    };
    let setting = blocking::spawn(cx.background_executor(), move |_| {
        let client = session.client()?;
        client.set_worktrees_dir(folder.as_deref())?;
        client.facts()
    });
    cx.spawn(async move |cx| match setting.await {
        Ok(facts) => cx.update(|cx| workspace_service::told_facts(host, facts, cx)),
        Err(error) => log::warn!("couldn't set where worktrees go: {error}"),
    })
    .detach();
}

fn keyboard(cx: &App) -> SettingsSection {
    let repeat = settings::get(cx).key_repeat;
    let off = !repeat.enabled;
    SettingsSection::new("Keyboard")
        .row(
            SettingRow::new("App-controlled arrow repeat")
                .description(
                    "Holding an arrow key repeats at the speed below instead of macOS's key \
                     repeat.",
                )
                .control(
                    div()
                        .debug_selector(|| "arrow-repeat".into())
                        .child(NativeSwitch::new(
                            "arrow-repeat",
                            |settings| settings.key_repeat.enabled,
                            |settings, on| settings.key_repeat.enabled = on,
                        )),
                ),
        )
        .row(
            SettingRow::new("Arrow repeat speed").disabled(off).control(
                NativeSlider::new(
                    "arrow-repeat-speed",
                    &SPEEDS,
                    |settings| settings.key_repeat.per_second,
                    |settings, speed| settings.key_repeat.per_second = speed,
                )
                .ends("Slow", "Fast")
                .disabled(off),
            ),
        )
        .row(
            SettingRow::new("Delay until repeat").disabled(off).control(
                NativeSlider::new(
                    "arrow-repeat-delay",
                    &DELAYS,
                    |settings| settings.key_repeat.delay_ms as f32,
                    |settings, delay| settings.key_repeat.delay_ms = delay as u64,
                )
                .ends("Long", "Short")
                .disabled(off),
            ),
        )
}

fn prefix_label(prefix: &BranchPrefix) -> String {
    match prefix {
        BranchPrefix::GitHubUser => "GitHub username".into(),
        BranchPrefix::Custom(prefix) => prefix.clone(),
        BranchPrefix::None => "None".into(),
    }
}

fn prefix_menu(current: &BranchPrefix) -> NativeMenu {
    NativeMenu::new()
        .menu_with_check(
            "GitHub username",
            *current == BranchPrefix::GitHubUser,
            Box::new(SetBranchPrefix(BranchPrefix::GitHubUser)),
        )
        .menu_with_check(
            "Custom",
            matches!(current, BranchPrefix::Custom(_)),
            Box::new(EditBranchPrefix),
        )
        .menu_with_check(
            "None",
            *current == BranchPrefix::None,
            Box::new(SetBranchPrefix(BranchPrefix::None)),
        )
}

/// Asks for a prefix of the user's own. Saving it empty means no prefix.
pub fn edit_branch_prefix(window: &mut Window, cx: &mut App) {
    let value = match &settings::get(cx).branch_prefix {
        BranchPrefix::Custom(prefix) => prefix.clone(),
        _ => String::new(),
    };
    let field = Field {
        ids: ["branch-prefix-cancel", "branch-prefix-save"],
        title: "Branch prefix".into(),
        note: "New branches go under it, as in prefix/fix-login. Leave it empty for none.".into(),
        placeholder: Some("e.g. your initials"),
        value,
        secret: false,
        keeps: "Save",
        save: Box::new(|value, cx| {
            let prefix = value.trim_matches('/').to_owned();
            settings::update(cx, |settings| {
                settings.branch_prefix = if prefix.is_empty() {
                    BranchPrefix::None
                } else {
                    BranchPrefix::Custom(prefix)
                }
            });
            Ok(Kept::Closes)
        }),
    };
    field_dialog::open(field, window, cx);
}
