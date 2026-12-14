//! Looking at devices: the list, a screenshot, a snapshot and a wait. None takes the device
//! from anyone.

use std::time::Instant;

use gpui_kit::{App, AsyncApp};
use koyo_app_api::ControlError;
use koyo_app_api::ops::device::{
    DeviceInfo, DeviceKind, DeviceListOutput, DeviceScreen, DeviceScreenshotInput,
    DeviceScreenshotOutput, DeviceSnapshotInput, DeviceSnapshotOutput, DeviceState,
    DeviceWaitInput, DeviceWaitOutput, Facing, SnapshotSource, StartStep,
};
use koyo_app_api::ops::image::Png;
use koyo_app_api::ops::shared::Controller;
use koyo_device_wire::{Answer, Ask, Orientation, Screen, Source, Step};

use super::{SCREENSHOT, SNAPSHOT, WAIT_SLACK, asking, pane_of, unexpected, which};
use crate::blocking;
use crate::browser::control::Holder;
use crate::control::Caller;
use crate::control::exec::Exec;
use crate::devices::connected::Connected;
use crate::devices::{self, Link, Standing};

/// How a picture faces.
pub(super) fn facing(orientation: Orientation) -> Facing {
    match orientation {
        Orientation::Portrait => Facing::Portrait,
        Orientation::PortraitUpsideDown => Facing::PortraitUpsideDown,
        Orientation::LandscapeLeft => Facing::LandscapeLeft,
        Orientation::LandscapeRight => Facing::LandscapeRight,
    }
}

pub(super) fn screen(screen: Screen) -> DeviceScreen {
    DeviceScreen {
        width: screen.size.width,
        height: screen.size.height,
        scale: screen.scale,
        orientation: facing(screen.orientation),
    }
}

/// Where a start is.
pub(super) fn step(step: Step) -> StartStep {
    match step {
        Step::Booting { first: true } => StartStep::FirstBoot,
        Step::Booting { first: false } => StartStep::Booting,
        Step::Picture => StartStep::Picture,
        Step::Input => StartStep::Input,
    }
}

/// How a device stands, as `device_list` says it, and what the person must put right.
pub(super) fn standing(link: &Link) -> (DeviceState, Option<String>) {
    match link.standing() {
        Standing::Ended { missing: None, why } => (DeviceState::Gone, Some(why.to_owned())),
        Standing::Ended {
            missing: Some(missing),
            why,
        } => {
            let state = if missing.needs_person() { DeviceState::NeedsPerson } else { DeviceState::Failed };
            (state, Some(why.to_owned()))
        }
        Standing::Off => (DeviceState::Off, None),
        Standing::Failed(why) => (DeviceState::Failed, Some(why.to_owned())),
        Standing::Ready(_) => (DeviceState::Ready, None),
        Standing::Locked(_) => (DeviceState::Locked, None),
        Standing::Starting(_) => (DeviceState::Starting, None),
    }
}

/// Who drives a device now.
fn controller(link: &Link) -> Option<Controller> {
    match &link.lease.control.holder {
        Some(Holder::Human { .. }) => Some(Controller::Person),
        Some(Holder::Agent { actor, .. }) => Some(Controller::Agent(actor.label.clone())),
        None => None,
    }
}

/// A device as it's listed, as it stands: a simulator, unless the caller says otherwise.
fn info(udid: &str, name: &str, system: &str, cx: &App) -> DeviceInfo {
    let link = devices::devices(cx).read(cx).existing(udid);
    let link = link.as_ref().map(|link| link.read(cx));
    let (state, missing) = link.map_or((DeviceState::Off, None), standing);
    DeviceInfo {
        device: udid.to_owned(),
        name: name.to_owned(),
        kind: DeviceKind::Simulator,
        system: system.to_owned(),
        state,
        missing,
        pane: pane_of(udid, cx),
        controller: link.and_then(controller),
        screen: link.and_then(Link::screen).map(screen),
        set: None,
    }
}

/// A real device plugged in: not started, it says the step it misses.
fn plugged_info(device: &Connected, cx: &App) -> DeviceInfo {
    let mut info = DeviceInfo {
        kind: DeviceKind::Device,
        ..info(&device.udid, &device.name, &device.system, cx)
    };
    if let (DeviceState::Off, Some((_, said))) = (info.state, &device.missing) {
        (info.state, info.missing) = (DeviceState::NeedsPerson, Some(said.clone()));
    }
    info
}

/// `device_list`: Koyo's simulators, read from its set afresh, and the iPhones and iPads plugged
/// in (as the watcher keeps them, else listed now), each as it stands.
pub(crate) fn list(cx: &mut App) -> Result<Exec<DeviceListOutput>, ControlError> {
    let set = devices::set_dir().ok_or_else(|| ControlError::internal("Koyo has no folder to keep its devices in."))?;
    let (path, asked) = (set.clone(), super::simctl_asked(cx));
    let listed = blocking::spawn(cx.background_executor(), move |may| {
        asked(may)?;
        devices::simulators::list(&path).map_err(ControlError::internal)
    });
    let registry = devices::devices(cx);
    let kept = registry.read(cx).watching() && matches!(registry.read(cx).connected, Some(Ok(_)));
    let since = Instant::now();
    let plugged = (!kept).then(|| cx.background_executor().spawn(async move { devices::connected::list() }));
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        let (simulators, plugged) = (listed.await?, match plugged {
            Some(listing) => Some(listing.await),
            None => None,
        });
        cx.update(|cx| {
            if let Some(plugged) = plugged {
                registry.update(cx, |registry, cx| registry.connected_afresh(plugged, since, cx));
            }
            let set = set.display().to_string();
            let mut devices: Vec<DeviceInfo> = (simulators.iter())
                .map(|simulator| DeviceInfo {
                    set: Some(set.clone()),
                    ..info(&simulator.udid, &simulator.name, &simulator.system, cx)
                })
                .collect();
            devices.extend(registry.read(cx).plugged().iter().map(|device| plugged_info(device, cx)));
            registry.update(cx, |registry, cx| registry.listed_afresh(simulators, cx));
            Ok(DeviceListOutput { devices })
        })
    })))
}

pub(crate) fn screenshot(caller: &Caller, input: &DeviceScreenshotInput, cx: &mut App) -> Result<Exec<DeviceScreenshotOutput>, ControlError> {
    let target = which(caller, input.device.as_deref(), input.pane, cx)?;
    let scale = input.scale()?;
    let name = target.name.clone();
    Ok(asking(&target, Ask::Screenshot { scale }, SCREENSHOT, cx, move |answer| match answer {
        Answer::Screenshot { png, size, scale } => Ok(DeviceScreenshotOutput {
            mime_type: Png,
            data: png.to_vec(),
            name,
            width: size.width,
            height: size.height,
            scale,
        }),
        other => Err(unexpected(&other)),
    }))
}

pub(crate) fn snapshot(caller: &Caller, input: &DeviceSnapshotInput, cx: &mut App) -> Result<Exec<DeviceSnapshotOutput>, ControlError> {
    let target = which(caller, input.device.as_deref(), input.pane, cx)?;
    let text = input.source == Some(SnapshotSource::Text);
    Ok(asking(&target, Ask::Snapshot { text }, SNAPSHOT, cx, |answer| match answer {
        Answer::Snapshot {
            tree,
            source,
            elements,
            truncated,
        } => Ok(DeviceSnapshotOutput {
            tree,
            source: match source {
                Source::Accessibility => SnapshotSource::Accessibility,
                Source::Text => SnapshotSource::Text,
            },
            elements,
            truncated,
        }),
        other => Err(unexpected(&other)),
    }))
}

pub(crate) fn wait(caller: &Caller, input: &DeviceWaitInput, cx: &mut App) -> Result<Exec<DeviceWaitOutput>, ControlError> {
    let target = which(caller, input.device.as_deref(), input.pane, cx)?;
    let (quiet_ms, timeout_ms) = (input.quiet_ms(), input.timeout_ms());
    let ask = Ask::Wait {
        quiet_ms: u32::try_from(quiet_ms).unwrap_or(u32::MAX),
        timeout_ms: u32::try_from(timeout_ms).unwrap_or(u32::MAX),
    };
    let limit = std::time::Duration::from_millis(timeout_ms) + WAIT_SLACK;
    Ok(asking(&target, ask, limit, cx, |answer| match answer {
        Answer::Waited { still, millis } => Ok(DeviceWaitOutput {
            still,
            millis: u64::from(millis),
        }),
        other => Err(unexpected(&other)),
    }))
}
