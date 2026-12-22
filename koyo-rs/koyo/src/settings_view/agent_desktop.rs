//! Settings → Agent desktop (`docs/agent-desktop.md` 11): whether agents have a desktop of
//! their own, the two grants its host needs as the host reports them, and what is on it.
//! Nothing here is reachable by `settings_set`: only the person turns it on or grants.

use gpui_kit::App;
use koyo_desk_wire::link::{DesktopState, Recording};

use super::components::{PillButton, SettingRow, SettingsSection, Status};
use super::native_switch::NativeSwitch;
use crate::agent_desktop::{self, Desk, Grants, State};
use crate::checklist::{Line, Mark};

pub fn sections(cx: &App) -> Vec<SettingsSection> {
    let desk = agent_desktop::desk(cx);
    let desk = desk.read(cx);
    let mut sections = vec![on_off(desk)];
    if let (State::Running, Some(grants)) = (&desk.state, desk.grants) {
        sections.push(access(grants));
        sections.push(desktop(desk));
    }
    sections
}

fn on_off(desk: &Desk) -> SettingsSection {
    let stands = match &desk.state {
        State::Off => Line::said(
            "Gives agents a desktop of their own to open and control apps, shown live in a Koyo \
             tab. Your pointer, keyboard and current desktop stay yours. While on, Koyo adds one \
             desktop in Mission Control, which opens briefly when that desktop is created or \
             removed.",
        ),
        State::Starting => Line::marked(Mark::Working, "Starting"),
        State::Running => Line::said(match &desk.desktop {
            Some(DesktopState::Ready { .. }) => "On. It's the last desktop in Mission Control.",
            Some(DesktopState::Missing { .. }) | None => {
                "On, but the desktop isn't ready yet. See what's missing below."
            }
        }),
        State::Failed(why) => Line::said(why.clone()),
    };
    let mut row = SettingRow::new("Agent desktop")
        .says(stands)
        .control(NativeSwitch::new(
            "agent-desktop-on",
            |settings| settings.agent_desktop,
            |settings, on| settings.agent_desktop = on,
        ));
    if matches!(desk.state, State::Failed(_)) {
        row = row.control(
            PillButton::new("agent-desktop-start", "Start again").on_click(|_, _, cx| {
                agent_desktop::desk(cx).update(cx, Desk::start);
            }),
        );
    }
    SettingsSection::new("Agent desktop").row(row)
}

/// A grant's row: what it's for, and how it stands.
fn grant(name: &'static str, status: Status, why: &'static str) -> SettingRow {
    SettingRow::new(name).description(why).control(status)
}

fn access(grants: Grants) -> SettingsSection {
    let (allowed, missing) = (|| Status::met("Allowed"), || Status::missing("Not allowed"));
    let recording = match grants.screen_recording {
        Recording::Given => allowed(),
        Recording::Missing => missing(),
        Recording::Refused => Status::missing("Refused by macOS"),
    };
    let mut section = SettingsSection::new("Access").rows([
        grant(
            "Accessibility",
            if grants.accessibility { allowed() } else { missing() },
            "Lets Koyo create the agent desktop and control the apps on it.",
        ),
        grant(
            "Screen Recording",
            recording,
            "Lets Koyo show the agent desktop in its tab and take screenshots for agents.",
        ),
    ]);
    if !grants.complete() {
        section = section.row(
            SettingRow::new("Set up")
                .description("Walks you through both permissions, then starts the desktop.")
                .control(
                    PillButton::new("agent-desktop-setup", "Set Up")
                        .on_click(|_, window, cx| agent_desktop::setup::open(window, cx)),
                ),
        );
    }
    section
}

fn desktop(desk: &Desk) -> SettingsSection {
    let stands = match &desk.desktop {
        Some(DesktopState::Ready { size, .. }) => Line::said(format!(
            "Ready. Same size as your display ({:.0} × {:.0}).",
            size.width, size.height
        )),
        Some(DesktopState::Missing { why }) => Line::said(format!("Not ready: {why}.")),
        None => Line::marked(Mark::Working, "Creating"),
    };
    let windows = &desk.windows;
    let mut apps: Vec<&str> = windows.iter().map(|window| window.app.as_str()).collect();
    apps.sort_unstable();
    apps.dedup();
    let open = if apps.is_empty() {
        "No apps open.".to_owned()
    } else {
        format!(
            "{} with {} {}.",
            apps.join(", "),
            windows.len(),
            if windows.len() == 1 {
                "window"
            } else {
                "windows"
            }
        )
    };
    SettingsSection::new("The desktop").rows([
        SettingRow::new("Desktop").says(stands),
        SettingRow::new("Apps").description(open),
    ])
}
