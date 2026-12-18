//! The steps of Settings → Remote access that change how it stands (RA-A-02, RA-A-08 to RA-A-11):
//! switching it on, a device joining said once, a device removed, staying awake while plugged in,
//! and switching off asking first while a terminal runs here.

use gpui_kit::App;
use koyo_gateway_control::Listening;

use super::{flip, members, page, page_words, shown, status};
use crate::modal;
use crate::place::Seat;
use crate::remote_access::{Shown, remote_access};
use crate::terminals::visual::lane::{open_terminal, running, start_long};
use crate::visual::lane::{Lane, Ran, Step};
use crate::visual::Result;

/// Says yes to the question open, if one is, saying what it asked.
fn answered(lane: &mut Lane, yes: bool) -> Result<Option<Vec<String>>> {
    let Some(asked) = lane.drawn.cx.read(modal::asked) else {
        return Ok(None);
    };
    lane.saw_all("asked", &asked);
    lane.picture("-asked")?;
    let dialog = lane.dialog()?;
    let button = if yes { "button-confirm-yes" } else { "button-confirm-cancel" };
    lane.saw(format!("pressed: {}", if yes { asked[3].as_str() } else { "Cancel" }));
    lane.click_noted(dialog, button)?;
    Ok(Some(asked))
}

/// RA-A-02: the switch flipped on: "On at <address>.", the address the step gives if it gives one.
/// This registers the daemons' jobs with the service manager, as the switch does.
pub fn on(lane: &mut Lane, step: &Step) -> Ran {
    page(lane)?;
    lane.saw("flipped: Remote access, on");
    lane.drawn.cx.update(|cx| flip(true, cx));
    lane.drawn.draw()?;
    lane.until("remote access on, or a question", |drawn| {
        let asked = drawn.cx.read(modal::asked).is_some();
        Ok(asked || status(drawn).is_some_and(|status| matches!(status.listening, Listening::At(_))))
    })?;
    answered(lane, true)?;
    lane.until("remote access on", |drawn| {
        Ok(status(drawn).is_some_and(|status| matches!(status.listening, Listening::At(_))))
    })?;
    let words = page_words(&lane.drawn);
    lane.saw_all("the page", &words);
    let wanted = step.address.as_ref().map_or_else(|| "On at ".to_owned(), |address| format!("On at {address}."));
    lane.expect_words(&words, &wanted)?;
    let standing = words.iter().find(|word| word.contains("On at ")).cloned().unwrap_or_default();
    Ok(format!("\"{standing}\""))
}

/// RA-A-08: a device joining said once: asked for from outside, then each notice heard, none said
/// twice; the one the step expects among them, if it names one.
pub fn joined_notice(lane: &mut Lane, step: &Step) -> Ran {
    let before = lane.notices().len();
    let asked = "Have a device join the pool (another device joining the other host's, say), then \
                 write control/RA-A-08.go";
    lane.outside("RA-A-08", asked)?;
    lane.until_notices(before)?;
    let notices = lane.notices();
    lane.saw_all("notices, all this run", &notices);
    let new = &notices[before.min(notices.len())..];
    lane.expect(!new.is_empty(), "a device said to have joined")?;
    let twice = new.iter().any(|said| new.iter().filter(|other| *other == said).count() > 1);
    lane.expect(!twice, "each said once")?;
    if let Some(name) = &step.expect {
        lane.expect_words(new, &format!("{name} joined your devices."))?;
    }
    Ok(format!("said once: {}", new.join(" / ")))
}

/// RA-A-09: the other host removed, with Remove and its question: its row goes.
pub fn removed(lane: &mut Lane, _: &Step) -> Ran {
    page(lane)?;
    let name = lane.plan.host.clone();
    let member = (members(&lane.drawn).unwrap_or_default().into_iter())
        .find(|member| member.name == name)
        .ok_or_else(|| format!("{name} isn't listed"))?;
    let window = lane.drawn.window;
    lane.saw(format!("pressed: Remove, on {name}'s row"));
    lane.click_noted(window, &format!("pill-remote-access-remove-{}", member.device))?;
    lane.until("the question", |drawn| Ok(drawn.cx.read(modal::asked).is_some()))?;
    answered(lane, true)?.ok_or("nothing was asked")?;
    lane.until(&format!("{name}'s row gone"), |drawn| {
        Ok(members(drawn).is_some_and(|members| members.iter().all(|member| member.name != name)))
    })?;
    let words = page_words(&lane.drawn);
    lane.saw_all("the page", &words);
    Ok(format!("{name} removed; its row went"))
}

/// Whether the gateway keeps the Mac awake, as it said last.
fn awake(lane: &Lane) -> Option<bool> {
    status(&lane.drawn).and_then(|status| status.stay_awake)
}

/// Sets Stay awake while plugged in to `on`, as its switch does, and waits for the gateway to say
/// so.
fn stay_awake_as(lane: &mut Lane, on: bool) -> Result<()> {
    lane.saw(format!("flipped: Stay awake while plugged in, {}", if on { "on" } else { "off" }));
    lane.drawn.cx.update(|cx: &mut App| {
        remote_access(cx).update(cx, |access, cx| access.stay_awake(on, cx));
    });
    lane.until("the gateway to say it", |drawn| {
        Ok(status(drawn).and_then(|status| status.stay_awake) == Some(on))
    })
}

/// RA-A-10: Stay awake while plugged in on, while it's checked from outside that the gateway keeps
/// the Mac awake, then off.
pub fn stay_awake(lane: &mut Lane, _: &Step) -> Ran {
    page(lane)?;
    lane.until("the gateway to say whether it keeps the Mac awake", |drawn| {
        Ok(status(drawn).is_some_and(|status| status.stay_awake.is_some()))
    })?;
    lane.saw(format!("before: {:?}", awake(lane)));
    stay_awake_as(lane, true)?;
    let words = page_words(&lane.drawn);
    lane.saw_all("the page, on", &words);
    lane.picture("-on")?;
    let asked = "Check that `pmset -g assertions` lists Koyo's gateway holding \
                 PreventUserIdleSystemSleep, on AC power; write what it says to \
                 control/RA-A-10.go";
    let checked = lane.outside("RA-A-10", asked)?;
    lane.saw(format!("checked outside: {checked}"));
    stay_awake_as(lane, false)?;
    let words = page_words(&lane.drawn);
    lane.saw_all("the page, off", &words);
    Ok("on, then off, as the gateway said".into())
}

/// RA-A-11: switching off while a terminal runs in this Mac's project: a question naming it;
/// Cancel leaves remote access on and the terminal running.
pub fn asks(lane: &mut Lane, step: &Step) -> Ran {
    let root = lane.plan.this_project.clone().ok_or("the plan gives no this_project")?;
    let id = Seat::here(&root);
    let shell = lane.drawn.shell.clone();
    let listed = (lane.drawn.cx)
        .read(|cx| shell.read(cx).shared.read(cx).workspace.project_at(&id).is_some());
    if !listed {
        let adding = lane.drawn.cx.update(|cx| {
            let shared = shell.read(cx).shared.clone();
            shared.update(cx, |shared, cx| shared.add_project_at(root.clone(), true, cx))
        });
        let mut added = None;
        let patience = lane.plan.patience();
        lane.drawn.finish(patience, async { added = Some(adding.await) })?;
        added.ok_or("it wasn't added")??;
        lane.saw(format!("added {} on this Mac, as a folder picked is", root.display()));
    }
    lane.select_main(&id)?;
    open_terminal(lane)?;
    start_long(lane, &step.marker())?;
    page(lane)?;
    lane.saw("flipped: Remote access, off");
    lane.drawn.cx.update(|cx| flip(false, cx));
    lane.until("the question", |drawn| Ok(drawn.cx.read(modal::asked).is_some()))?;
    let asked = answered(lane, false)?.ok_or("nothing was asked")?;
    lane.until("the question gone", |drawn| Ok(drawn.cx.read(modal::window).is_none()))?;
    let state = shown(&lane.drawn);
    lane.saw(format!("after Cancel: {state:?}"));
    lane.expect(matches!(state, Shown::On { .. }), "remote access still on")?;
    lane.select_main(&id)?;
    lane.until("the terminal still running", |drawn| Ok(running(drawn)))?;
    lane.expect(asked[1].contains("ends the terminals running on this Mac"), "the question names what it ends")?;
    Ok(format!("asked \"{}\": \"{}\"; Cancel left it on", asked[0], asked[1]))
}
