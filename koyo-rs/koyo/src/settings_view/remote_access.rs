//! Settings → Remote access (`docs/remote.md` 10.1): the switch, which shows where it goes while
//! it switches, and alone then, beside a spinner; and while it's on, where the gateway listens,
//! staying awake while plugged in, and your devices as the gateway's feed says them, each
//! another's to remove, this Mac's with a code to show (`add_device`) and a pool to join (`join`). What it shows is `crate::remote_access`'s, and every act is `koyo remote`'s,
//! asked first when it would end the terminals running here, as a quit asks. A device that
//! needs a newer Koyo says so, with Update beside it (7.6), which asks first when the update
//! would end its terminals or its chats at work (`update`) and shows each step in its row; this
//! Mac, when it's the one behind, offers its own update as About does. Add Server over SSH
//! installs Koyo on a Linux server and adds it (`add_host`), and a server's row says how Cloud
//! stands there, as the app follows it, with Try Again while it isn't ready (`docs/cloud.md`
//! 6.5). Nothing here is reachable by `settings_set`.

mod add_device;
mod add_host;
mod join;
mod qr;
#[cfg(test)]
mod tests;
mod update;
#[cfg(feature = "visual-check")]
pub mod lane;
#[cfg(feature = "visual-check")]
pub mod visual;
mod why;

use gpui_kit::{App, ElementId, SharedString, Window};
use koyo_gateway_control::update::{Daemon, Step};
use koyo_gateway_control::{Behind, Listening, Member, Status};
use koyo_host::remote::{self, Listed, Running};
use koyo_workspace_control::Readiness;

use super::about;
use super::components::{PillButton, SettingRow, SettingsSection};
use crate::checklist::{Line, Mark};
use crate::modal::{self, Confirm, Tone};
use crate::place::HostId;
use crate::remote_access::enrolment;
use crate::remote_access::{Event, RemoteAccess, Shown, Updating, joining, remote_access};
use crate::toggle::Toggle;
use crate::updates;
use crate::workspace_service;

/// What the switch's row says while remote access is off.
const OFF: &str = "Reach your other computers' chats and terminals, and this one's from them, \
                   over Tailscale.";
/// What it says while the gateway listens nowhere.
const NO_TAILSCALE: &str = "Tailscale isn't running on this Mac.";
/// What it says while the gateway that answers is on no network: one the window started holds
/// the place of the one remote access keeps.
const GATEWAY_OFF: &str = "Koyo's gateway isn't on the network.";
/// What this Mac's row says while it's the only device.
const ALONE: &str = "Only this Mac so far.";
/// What the switch's row says until remote access is read, a spinner turning beside it.
const CHECKING: &str = "Checking whether it's on";
/// What it says while remote access switches on, and off, a spinner turning beside it.
const TURNING_ON: &str = "Turning on";
const TURNING_OFF: &str = "Turning off";
/// What Your devices says until the gateway's feed lists them, a spinner turning beside it.
const LOOKING: &str = "Looking for them";

/// Has remote access read at launch and, on a Mac, the daemons' jobs loaded over SSH taken over
/// (`docs/remote.md` 7.4), asking over the window first while terminals run; and says once, as a
/// notice, each device that joins.
pub fn follow(cx: &mut App) {
    let access = remote_access(cx);
    cx.subscribe(&access, |_, event, cx| match event {
        Event::Joined(member) => {
            let (device, said) = (member.device, joining(member));
            #[cfg(target_os = "macos")]
            crate::native::notifications::post(&format!("remote-access-joined:{device}"), &said, "");
            #[cfg(not(target_os = "macos"))]
            log::info!("remote access: {device}: {said}");
        }
        Event::On => {}
        #[cfg(target_os = "macos")]
        Event::TakeOver(running) => ask_take_over(running, cx),
    })
    .detach();
    crate::remote_access::start(cx);
}

pub fn sections(cx: &App) -> Vec<SettingsSection> {
    let access = remote_access(cx);
    let access = access.read(cx);
    let mut sections = vec![switch(access)];
    if let (None, Shown::On { members, .. }) = (access.switching(), access.shown()) {
        sections.push(devices(access, members.as_deref(), cx));
    }
    sections
}

/// The switch, saying how remote access stands, or where it goes while it switches, and staying
/// awake while it's on.
fn switch(access: &RemoteAccess) -> SettingsSection {
    let shown = access.shown();
    let said = access.said().map_or_else(|| standing(shown, access.switching()), Line::said);
    let (on, takes) = position(access);
    let toggle = Toggle::new("remote-access", on, flip).enabled(takes);
    let section = SettingsSection::new("Remote access")
        .row(says(SettingRow::new("Remote access"), said).control(toggle));
    let (
        None,
        Shown::On {
            status: Status {
                stay_awake: Some(awake),
                ..
            },
            ..
        },
    ) = (access.switching(), shown)
    else {
        return section;
    };
    let awake = Toggle::new("remote-access-stay-awake", *awake, |on, cx| {
        remote_access(cx).update(cx, |access, cx| access.stay_awake(on, cx));
    });
    section.row(SettingRow::new("Stay awake while plugged in").control(awake))
}

/// Where the switch shows remote access, on or off, and whether it takes a click: where a switch
/// under way goes, taking none until it's there; else on while remote access is, taking one once
/// it's read.
fn position(access: &RemoteAccess) -> (bool, bool) {
    let shown = access.shown();
    match access.switching() {
        Some(on) => (on, false),
        None => (matches!(shown, Shown::On { .. }), *shown != Shown::Reading),
    }
}

/// How remote access stands, `shown`, as the switch's row says it: while it switches, `switching`,
/// where it goes, and until it's read, that it checks, each beside a spinner.
fn standing(shown: &Shown, switching: Option<bool>) -> Line {
    let listening = match (switching, shown) {
        (Some(true), _) => return Line::marked(Mark::Working, TURNING_ON),
        (Some(false), _) => return Line::marked(Mark::Working, TURNING_OFF),
        (None, Shown::Reading) => return Line::marked(Mark::Working, CHECKING),
        (None, Shown::Off) => return Line::said(OFF),
        (None, Shown::Unknown(why)) => return Line::said(why.clone()),
        (None, Shown::On { status, .. }) => &status.listening,
    };
    Line::said(match listening {
        Listening::At(addresses) => addresses.first().map_or_else(
            || NO_TAILSCALE.to_owned(),
            |address| format!("On at {}.", remote::written(*address)),
        ),
        Listening::Absent => NO_TAILSCALE.to_owned(),
        Listening::Failed(reason) => format!("Koyo can't listen on Tailscale here: {reason}."),
        Listening::Off => GATEWAY_OFF.to_owned(),
    })
}

/// `row` saying `line`: beside its mark while it has one, as while what it says is read, and
/// once it has none, as what the row does.
fn says(row: SettingRow, line: Line) -> SettingRow {
    if line.mark.is_some() {
        row.stands(line)
    } else {
        row.description(line.words)
    }
}

/// Your devices, this Mac first, each with its state: this Mac's row shows a code and joins a
/// pool, every other's removes it, and updates it when it's behind.
fn devices(access: &RemoteAccess, members: Option<&[Member]>, cx: &App) -> SettingsSection {
    let section = SettingsSection::new("Your devices");
    let Some(members) = members else {
        let looking = Line::marked(Mark::Working, LOOKING);
        return section.row(SettingRow::new("Your devices").stands(looking));
    };
    let alone = members.iter().all(|member| member.this_device);
    section
        .rows(remote::listed(members.to_vec()).into_iter().map(|device| {
            let updating = access.updating(&device.member.device);
            row(device, alone, updating, cx)
        }))
        .row(add_host_row(access))
}

/// Adding a server over SSH (`docs/remote.md` 8, `docs/cloud.md` 6.5): what this Koyo can add,
/// and the button that does, unless it can add none.
fn add_host_row(access: &RemoteAccess) -> SettingRow {
    let adds = access.adds();
    let row = says(SettingRow::new("Servers over SSH"), adds.said());
    if !adds.adds_any() {
        return row;
    }
    row.control(
        PillButton::new("remote-access-add-host", "Add Server over SSH")
            .on_click(|_, window, cx| add_host::open(window, cx)),
    )
}

fn row(device: Listed, alone: bool, updating: Option<&Updating>, cx: &App) -> SettingRow {
    let Listed {
        label,
        state,
        member,
    } = device;
    let row = SettingRow::new(label);
    if member.this_device {
        let row = if alone { row.description(ALONE) } else { row.stands(Line::said(state)) };
        return row
            .control(
                PillButton::new("remote-access-add", "Add Device")
                    .on_click(|_, window, cx| show_code(window, cx)),
            )
            .control(
                PillButton::new("remote-access-join", "Join")
                    .on_click(|_, window, cx| join::open(window, cx)),
            );
    }
    let host = HostId::Member(member.device);
    let now = workspace_service::cloud_now(&host, cx).map(|cloud| &cloud.readiness);
    let tries = now.is_some_and(enrolment::tries_again);
    let mark = stands(updating, now, &member);
    let cloud = workspace_service::cloud(&host, cx);
    let cloud = cloud.map(|cloud| of_cloud(&cloud.readiness, &member.name));
    let said = |stands: String| match &cloud {
        Some(cloud) => format!("{stands} · {cloud}"),
        None => stands,
    };
    let (words, row) = match (updating, &member.behind) {
        (Some(failed @ Updating::Failed(_)), _) => {
            (said(updating_words(failed)), row.control(update_button(&member)))
        }
        (Some(updating), _) => (said(updating_words(updating)), row),
        (None, Some(Behind::ThatDevice { .. })) => {
            (said(state), row.control(update_button(&member)))
        }
        (None, Some(Behind::ThisDevice { .. })) => {
            (said(state), about::updating(row, &updates::shown(cx), cx))
        }
        (None, None) => (said(state), row),
    };
    let row = row.stands(Line {
        words,
        aside: None,
        mark,
        step: false,
    });
    let row = if tries {
        row.control(try_again_button(host, &member, cx))
    } else {
        row
    };
    let id = ElementId::Name(SharedString::from(format!(
        "remote-access-remove-{}",
        member.device
    )));
    row.control(
        PillButton::new(id, "Remove").on_click(move |_, window, cx| {
            ask_remove(member.clone(), window, cx);
        }),
    )
}

/// How a device's row marks how it stands, `member`, `updating` as it says and Cloud there as
/// `cloud` says it is, none while its service hasn't said it since it connected: an X where its
/// update failed, or Cloud there isn't ready for what Try Again can change, even while the other
/// is under way, as it waits on the person; else a spinner while it updates or prepares for
/// Cloud; a check once it's connected, current and ready for Cloud; and no mark otherwise, as for
/// a device that isn't a server, or Cloud there only as it last was.
fn stands(updating: Option<&Updating>, cloud: Option<&Readiness>, member: &Member) -> Option<Mark> {
    if matches!(updating, Some(Updating::Failed(_))) || cloud.is_some_and(enrolment::tries_again) {
        return Some(Mark::Failed);
    }
    if updating.is_some() || matches!(cloud, Some(Readiness::Preparing { .. })) {
        return Some(Mark::Working);
    }
    let ready = matches!(cloud, Some(Readiness::Ready));
    (ready && member.connected && member.behind.is_none()).then_some(Mark::Done)
}

/// What a server's row says of Cloud there, `readiness`, after how the server stands
/// (`docs/cloud.md` 6.5): that it's ready, that it's being prepared, or why it isn't ready, as
/// Add Server's sheet says it; the row's mark beside it is how the server stands ([`stands`]).
fn of_cloud(readiness: &Readiness, server: &str) -> String {
    match readiness {
        Readiness::Ready => "Ready for Cloud".to_owned(),
        Readiness::Preparing { .. } => "Preparing for Cloud".to_owned(),
        Readiness::NotReady { reason, .. } => reason.sentence(server),
    }
}

/// Try Again, beside a server that isn't ready for Cloud (`docs/cloud.md` 6.5): has `host`,
/// the server `member` is, prepare for Cloud again from its start, as Add Server's sheet does,
/// spinning until it answers.
fn try_again_button(host: HostId, member: &Member, cx: &App) -> PillButton {
    let id = ElementId::Name(SharedString::from(format!(
        "remote-access-try-again-{}",
        member.device
    )));
    let name = member.name.clone();
    PillButton::new(id, "Try Again")
        .busy(workspace_service::trying(&host, cx))
        .on_click(move |_, _, cx| {
            let trying = workspace_service::try_again(host, cx);
            let name = name.clone();
            cx.spawn(async move |_| {
                if let Err(why) = trying.await {
                    log::warn!("couldn't ask {name} to prepare for Cloud again: {why}");
                }
            })
            .detach();
        })
}

/// Update, beside a device behind this Mac.
fn update_button(member: &Member) -> PillButton {
    let id = ElementId::Name(SharedString::from(format!(
        "remote-access-update-{}",
        member.device
    )));
    let member = member.clone();
    PillButton::new(id, "Update").on_click(move |_, _, cx| ask_to_update(member.clone(), false, cx))
}

/// What a device's row says while it updates, of this Koyo's release, beside the row's spinner
/// until it fails.
fn updating_words(updating: &Updating) -> String {
    let version = env!("CARGO_PKG_VERSION");
    match updating {
        Updating::Asked => format!("Updating to Koyo {version}"),
        Updating::Step(Step::Downloading { received, of }) => {
            let percent = (received.saturating_mul(100))
                .checked_div(*of)
                .unwrap_or(100);
            format!("Downloading Koyo {version}: {percent}%")
        }
        Updating::Step(Step::Checking) => format!("Checking Koyo {version}"),
        Updating::Step(Step::Unpacking) => format!("Unpacking Koyo {version}"),
        Updating::Step(Step::Installing) => format!("Installing Koyo {version}"),
        Updating::Step(Step::Installed) => format!("Koyo {version} is installed."),
        Updating::Step(Step::Restarting(daemon)) => {
            let daemon = match daemon {
                Daemon::Terminals => "the terminal daemon",
                Daemon::Chats => "the agent host",
                Daemon::Workspace => "the workspace service",
                Daemon::Gateway => "the gateway",
            };
            format!("Restarting {daemon} on Koyo {version}")
        }
        Updating::Reconnecting => format!("Updated to Koyo {version}. Reconnecting"),
        Updating::Failed(why) => format!("Couldn't update. {why}"),
    }
}

/// Asks `member` to update, ending what runs there if `end_terminals`; asks first, over the
/// window, when that would end its terminals or its chats at work.
pub(super) fn ask_to_update(member: Member, end_terminals: bool, cx: &mut App) {
    let asking = member.clone();
    let updating =
        remote_access(cx).update(cx, |access, cx| access.update(asking, end_terminals, cx));
    cx.spawn(async move |cx| {
        if let Some(held) = updating.await {
            cx.update(|cx| {
                over_window(cx, move |window, cx| update::ask(member, &held, window, cx));
            });
        }
    })
    .detach();
}

/// Flips the switch, asking first when it would end the terminals running here.
fn flip(on: bool, cx: &mut App) {
    let switching = remote_access(cx).update(cx, |access, cx| access.switch(on, false, cx));
    cx.spawn(async move |cx| {
        if let Some(running) = switching.await {
            cx.update(|cx| ask_switch(on, &running, cx));
        }
    })
    .detach();
}

/// Asks whether to switch remote access on or off though it ends `running`, as a quit asks
/// whether to stop what runs.
fn ask_switch(on: bool, running: &[Running], cx: &mut App) {
    let question = switching(on, running);
    over_window(cx, move |window, cx| {
        let switch = move |cx: &mut App| {
            let access = remote_access(cx);
            access
                .update(cx, |access, cx| access.switch(on, true, cx))
                .detach();
        };
        modal::confirm(question, switch, window, cx);
    });
}

/// What's asked before switching remote access on or off ends `running`.
fn switching(on: bool, running: &[Running]) -> Confirm {
    let (title, doing, yes) = if on {
        (
            "Turn on remote access?",
            "Switching remote access on",
            "Turn On",
        )
    } else {
        (
            "Turn off remote access?",
            "Switching remote access off",
            "Turn Off",
        )
    };
    Confirm {
        title: title.to_owned(),
        text: ending(doing, running),
        yes,
        no: "Cancel",
        tone: Tone::Danger,
    }
}

/// Asks, at launch, whether the daemons started over SSH may restart in this login, which ends
/// `running` (`docs/remote.md` 7.4); a no leaves them, to ask again at the next launch.
#[cfg(target_os = "macos")]
fn ask_take_over(running: &[Running], cx: &mut App) {
    let question = taking_over(running);
    over_window(cx, move |window, cx| {
        let restart = |cx: &mut App| {
            remote_access(cx).update(cx, |access, cx| access.take_over(true, cx));
        };
        modal::confirm(question, restart, window, cx);
    });
}

/// What's asked before the daemons started over SSH restart in this login, ending `running`.
#[cfg(target_os = "macos")]
fn taking_over(running: &[Running]) -> Confirm {
    Confirm {
        title: "Restart Koyo's services?".to_owned(),
        text: format!(
            "Koyo's services were started over SSH. Restarted in your login, they can read the \
             Keychain. {}",
            ending("Restarting them", running)
        ),
        yes: "Restart",
        no: "Cancel",
        tone: Tone::Danger,
    }
}

/// What `doing` ends, as `koyo remote` says it: "Switching remote access on ends the terminals
/// running on this Mac: build, serve."
fn ending(doing: &str, running: &[Running]) -> String {
    let names: Vec<&str> = running
        .iter()
        .map(|terminal| terminal.name.as_str())
        .collect();
    format!(
        "{doing} ends the terminals running on this Mac: {}.",
        names.join(", ")
    )
}

/// Asks whether to remove `member` from your devices, as a removal asks.
fn ask_remove(member: Member, window: &mut Window, cx: &mut App) {
    let question = Confirm {
        title: format!("Remove {}?", member.name),
        text: "It's removed from all your devices for good. To come back, it joins again with a \
               new code."
            .to_owned(),
        yes: "Remove",
        no: "Cancel",
        tone: Tone::Danger,
    };
    let remove = move |cx: &mut App| {
        remote_access(cx).update(cx, |access, cx| access.remove(member, cx));
    };
    modal::confirm(question, remove, window, cx);
}

/// Makes a code and shows it over `window`; why it couldn't is said under the switch.
fn show_code(window: &mut Window, cx: &mut App) {
    let over = window.window_handle();
    let minting = remote_access(cx).update(cx, RemoteAccess::mint_code);
    cx.spawn(async move |cx| {
        let Some(code) = minting.await else {
            return;
        };
        cx.update(|cx| {
            (over.update(cx, |_, window, cx| add_device::open(&code, window, cx))).ok();
        });
    })
    .detach();
}

/// Runs `asking` over the app's window, if it's open.
fn over_window(cx: &mut App, asking: impl FnOnce(&mut Window, &mut App) + 'static) {
    let Some((window, _)) = crate::control::main_shell(cx) else {
        return;
    };
    (window.update(cx, |_, window, cx| asking(window, cx))).ok();
}
