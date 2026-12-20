//! Settings → Remote access on a lane (RA-A), for the lane check (`visual::lane`): the page as it
//! stands, the switch, Add Device with the code another device joins with, Join with the right
//! code, a wrong one and an address nothing answers on, Remove, Stay awake, switching off and on
//! while a terminal runs, which it outlives, and the row that adds a server over SSH. The switches are the
//! system's own, so they're flipped as they flip; every other control is pressed where it's drawn.

use gpui_kit::{AnyWindowHandle, Focusable as _};
use koyo_gateway_control::{Member, Status};

use super::add_device::AddDevice;
use super::join::JoinDialog;
use super::why::Why;
use super::{flip, sections};
use crate::modal;
use crate::navigation::SettingsPage;
use crate::remote_access::{Shown, remote_access};
use crate::visual::lane::{Lane, Ran, Step};
use crate::visual::{Drawn, Result};

mod switching;

/// What the page says while remote access is off (`docs/remote.md` 10.1).
const OFF: &str =
    "Reach your other computers' chats and terminals, and this one's from them, over Tailscale.";
/// What Add Device says of the code (10.1).
const CODE_NOTE: &str = "Good for 5 minutes. The device that uses it can control Koyo on all \
                         your devices. So can everything running as you on it, agents included.";

/// The step `id` takes, if it's one of the page's.
pub fn steps(id: &str) -> Option<fn(&mut Lane, &Step) -> Ran> {
    Some(match id {
        "RA-A-01" => off,
        "RA-A-02" => switching::on,
        "RA-A-03" => alone,
        "RA-A-04" => add_device,
        "RA-A-05" => joined,
        "RA-A-06" => wrong_code,
        "RA-A-07" => unreachable,
        "RA-A-08" => switching::joined_notice,
        "RA-A-09" => switching::removed,
        "RA-A-10" => switching::stay_awake,
        "RA-A-11" => switching::outlived,
        "RA-A-12" => add_host_row,
        _ => return None,
    })
}

/// Shows Settings → Remote access, once remote access is read: what the page says.
fn page(lane: &mut Lane) -> Result<Vec<String>> {
    let shell = lane.drawn.shell.clone();
    lane.drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            let (by, page) = (shell.win, Some(SettingsPage::RemoteAccess));
            (shell.shared).update(cx, |shared, cx| shared.open_settings_page(by, page, cx));
        });
    });
    lane.until("remote access read", |drawn| Ok(shown(drawn) != Shown::Reading))?;
    lane.drawn.draw()?;
    Ok(page_words(&lane.drawn))
}

/// What the page says now.
fn page_words(drawn: &Drawn) -> Vec<String> {
    drawn.cx.read(|cx| sections(cx).iter().flat_map(crate::settings_view::components::SettingsSection::words).collect())
}

/// How remote access stands, as the page shows it.
fn shown(drawn: &Drawn) -> Shown {
    drawn.cx.read(|cx| remote_access(cx).read(cx).shown().clone())
}

/// The devices of the pool, once the gateway's feed said them.
fn members(drawn: &Drawn) -> Option<Vec<Member>> {
    match shown(drawn) {
        Shown::On { members, .. } => members,
        _ => None,
    }
}

/// What the gateway says of itself, while remote access is on.
fn status(drawn: &Drawn) -> Option<Status> {
    match shown(drawn) {
        Shown::On { status, .. } => Some(status),
        _ => None,
    }
}

/// RA-A-01: remote access off: the switch off, and the sentence that says what it's for.
fn off(lane: &mut Lane, _: &Step) -> Ran {
    let words = page(lane)?;
    lane.saw_all("the page", &words);
    let state = shown(&lane.drawn);
    lane.expect(state == Shown::Off, format!("the switch off, not {state:?}"))?;
    lane.expect_words(&words, OFF)?;
    Ok("off, saying what it's for".into())
}

/// RA-A-03: alone in the pool: one row, this Mac's, its name and "Only this Mac so far."
fn alone(lane: &mut Lane, _: &Step) -> Ran {
    page(lane)?;
    lane.until("the pool's devices", |drawn| Ok(members(drawn).is_some()))?;
    let words = page_words(&lane.drawn);
    lane.saw_all("the page", &words);
    let devices = members(&lane.drawn).unwrap_or_default();
    lane.expect(devices.len() == 1, format!("one device, not {}", devices.len()))?;
    for device in &devices {
        lane.expect_words(&words, &device.name)?;
    }
    lane.expect_words(&words, "Only this Mac so far.")?;
    Ok("one row, this Mac's".into())
}

/// RA-A-04: Add Device: the code drawn and written, "<address> · NNNN NNNN", and what it lets a
/// device do; once a device joined with it from outside, the device listed.
fn add_device(lane: &mut Lane, _: &Step) -> Ran {
    page(lane)?;
    let before = members(&lane.drawn).unwrap_or_default();
    let window = lane.drawn.window;
    lane.saw("pressed: Add Device");
    lane.click_noted(window, "pill-remote-access-add")?;
    lane.until("Add Device open", |drawn| Ok(drawn.cx.read(modal::current::<AddDevice>).is_some()))?;
    let dialog = lane.drawn.cx.read(modal::current::<AddDevice>).ok_or("Add Device closed")?;
    let (words, written) = lane.drawn.cx.read(|cx| {
        let dialog = dialog.read(cx);
        (dialog.words(), dialog.written().to_owned())
    });
    lane.saw_all("Add Device", &words);
    lane.picture("-code")?;
    lane.expect(written_code(&written), format!("\"{written}\" written as <address> · NNNN NNNN"))?;
    lane.expect_words(&words, CODE_NOTE)?;
    let asked = format!("Join with this code from the other device:\n{written}\nthen write control/RA-A-04.go");
    lane.outside("RA-A-04", &asked)?;
    let done = lane.dialog()?;
    lane.click_noted(done, "button-remote-access-code-done")?;
    lane.until("the device that joined listed", |drawn| {
        Ok(members(drawn).is_some_and(|now| now.len() > before.len()))
    })?;
    let words = page_words(&lane.drawn);
    lane.saw_all("the page", &words);
    let notices = lane.notices();
    lane.saw_all("notices", &notices);
    let joined: Vec<String> = (members(&lane.drawn).unwrap_or_default().into_iter())
        .filter(|member| !before.iter().any(|was| was.device == member.device))
        .map(|member| member.name)
        .collect();
    Ok(format!("code {written}; {} joined", joined.join(", ")))
}

/// Whether `written` is an address, " · ", and two groups of four digits.
fn written_code(written: &str) -> bool {
    let Some((address, code)) = written.split_once(" · ") else {
        return false;
    };
    let groups: Vec<&str> = code.split(' ').collect();
    !address.is_empty()
        && groups.len() == 2
        && groups.iter().all(|group| group.len() == 4 && group.chars().all(|c| c.is_ascii_digit()))
}

/// Opens Join from the page: its window.
fn open_join(lane: &mut Lane) -> Result<AnyWindowHandle> {
    page(lane)?;
    let window = lane.drawn.window;
    lane.saw("pressed: Join");
    lane.click_noted(window, "pill-remote-access-join")?;
    lane.until("Join open", |drawn| Ok(drawn.cx.read(modal::current::<JoinDialog>).is_some()))?;
    lane.dialog()
}

/// Types `address` and `code` in Join's fields and presses Join: what it said if it refused, once
/// it answered; none once it closed.
fn join_with(lane: &mut Lane, dialog: AnyWindowHandle, address: &str, code: &str) -> Result<Option<String>> {
    let join = lane.drawn.cx.read(modal::current::<JoinDialog>).ok_or("Join closed")?;
    lane.type_in(dialog, address)?;
    (lane.drawn.cx.update_window(dialog, |_, window, cx| {
        let field = join.read(cx).code.clone();
        field.focus_handle(cx).focus(window, cx);
    }))
    .map_err(|error| error.to_string())?;
    lane.type_in(dialog, code)?;
    lane.saw(format!("typed: {address} and {code}"));
    lane.click_noted(dialog, "button-remote-access-join")?;
    lane.until("Join to answer", |drawn| {
        Ok(drawn.cx.read(|cx| {
            modal::current::<JoinDialog>(cx).is_none_or(|join| join.read(cx).refused.is_some())
        }))
    })?;
    Ok(lane.drawn.cx.read(|cx| {
        let join = modal::current::<JoinDialog>(cx)?;
        join.read(cx).refused.as_ref().map(ToString::to_string)
    }))
}

/// RA-A-05: Join with the address and code the other device shows, put in
/// `control/RA-A-05.join` from outside: the dialog closes, and the device is listed "Connected".
fn joined(lane: &mut Lane, _: &Step) -> Ran {
    let dialog = open_join(lane)?;
    let asked = "Write the other host's address and code, as `koyo remote code` prints them, to \
                 control/RA-A-05.join, then write control/RA-A-05.go";
    lane.outside("RA-A-05", asked)?;
    let (address, code) = address_and_code(&lane.control_file("RA-A-05.join")?)?;
    if let Some(refused) = join_with(lane, dialog, &address, &code)? {
        lane.saw(format!("Join said: {refused}"));
        return Err(format!("Join said: {refused}"));
    }
    let name = lane.plan.host.clone();
    lane.until(&format!("{name} listed Connected"), |drawn| {
        Ok(members(drawn).is_some_and(|members| {
            members.iter().any(|member| member.name == name && member.connected)
        }))
    })?;
    let words = page_words(&lane.drawn);
    lane.saw_all("the page", &words);
    lane.expect_words(&words, &format!("{name}: Connected"))?;
    Ok(format!("joined {address}; {name} Connected"))
}

/// The address and the code `printed` says, as `koyo remote code` prints them:
/// "100.101.102.103 · 4821 9937".
fn address_and_code(printed: &str) -> Result<(String, String)> {
    let words: Vec<&str> = printed.split_whitespace().filter(|word| *word != "·").collect();
    match words.as_slice() {
        [address, code @ ..] if !code.is_empty() => Ok(((*address).to_owned(), code.join(" "))),
        _ => Err(format!("\"{printed}\" isn't an address and a code")),
    }
}

/// RA-A-06: Join with the right address and a wrong code: "That code didn't work."
fn wrong_code(lane: &mut Lane, step: &Step) -> Ran {
    let address = match &step.address {
        Some(address) => address.clone(),
        None => address_and_code(&lane.control_file("RA-A-05.join")?)?.0,
    };
    let code = step.code.clone().unwrap_or_else(|| "0000 0000".to_owned());
    let dialog = open_join(lane)?;
    let refused = join_with(lane, dialog, &address, &code)?;
    lane.picture("-refused")?;
    lane.close_dialog()?;
    let refused = refused.ok_or("Join closed: the code worked")?;
    lane.saw(format!("Join said: {refused}"));
    lane.expect(refused == "That code didn't work.", "\"That code didn't work.\"")?;
    Ok(format!("\"{refused}\""))
}

/// RA-A-07: Join with an address nothing answers on: "Can't reach <address>.", and Why? listing
/// what it may be, with Show Rule and Copy.
fn unreachable(lane: &mut Lane, step: &Step) -> Ran {
    let address = step.address.clone().ok_or("the plan gives RA-A-07 no address")?;
    let code = step.code.clone().unwrap_or_else(|| "4821 9937".to_owned());
    let dialog = open_join(lane)?;
    let refused = join_with(lane, dialog, &address, &code)?.ok_or("Join closed: it joined")?;
    lane.saw(format!("Join said: {refused}"));
    lane.picture("-refused")?;
    lane.expect(refused == format!("Can't reach {address}."), format!("\"Can't reach {address}.\""))?;
    lane.saw("pressed: Why?");
    lane.click_noted(dialog, "button-remote-access-join-why")?;
    lane.until("Why? open", |drawn| Ok(drawn.cx.read(modal::current::<Why>).is_some()))?;
    let why = lane.dialog()?;
    lane.saw("pressed: Show Rule");
    lane.click_noted(why, "button-remote-access-show-rule")?;
    let words = lane.drawn.cx.read(|cx| modal::current::<Why>(cx).map(|why| why.read(cx).words()));
    let words = words.ok_or("Why? closed")?;
    lane.saw_all("Why?", &words);
    lane.picture("-why")?;
    lane.close_dialog()?;
    lane.expect_words(&words, "Show Rule")?;
    lane.expect_words(&words, "Copy")?;
    Ok(format!("\"{refused}\"; Why? lists {} lines", words.len()))
}

/// RA-A-12: the row that adds a server over SSH: the sentence this build says, and its button
/// only where it can add one.
fn add_host_row(lane: &mut Lane, step: &Step) -> Ran {
    let words = page(lane)?;
    lane.saw_all("the page", &words);
    let row = (words.iter()).find(|word| word.starts_with("Servers over SSH")).cloned();
    let row = row.ok_or("no Servers over SSH row")?;
    let adds = lane.drawn.cx.read(|cx| remote_access(cx).read(cx).adds().adds_any());
    let button = crate::visual::noted("pill-remote-access-add-host").is_some();
    lane.saw(format!("Add Server over SSH offered: {button}"));
    lane.expect(button == adds, "the button only where a server can be added")?;
    lane.expect_planned(step, &words)?;
    Ok(format!("\"{row}\"{}", if button { ", with Add Server over SSH" } else { "" }))
}
