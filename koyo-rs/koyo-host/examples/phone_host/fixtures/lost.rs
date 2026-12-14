//! A host lost and found again (`phone_host fixtures`): its gateway stopped and started, which
//! a phone sees as the host being reconnected to, then offline once a call to it fails, and a
//! terminal attached there as its connection down and up again.

use std::path::Path;

use koyo_gateway_control::DeviceId;
use koyo_phone::{Act, Answer, DeviceState, Request, State, Update};

use super::terminals::grid;
use super::{Recorder, connected, put};
use crate::host::{Failed, Host};

/// Captures what `phone` says as `host`'s gateway stops and starts again: of the host, then of
/// a terminal of `project` attached there, the two apart, as they come in no set order.
pub fn capture(
    host: &Host,
    phone: &Recorder,
    out: &Path,
    device: DeviceId,
    project: &Path,
) -> Result<(), Failed> {
    let stands = |wanted: DeviceState| {
        move |state: &State| {
            matches!(state, State::Member { devices, .. } if devices
                .iter()
                .any(|shown| shown.key == device && shown.state == wanted))
        }
    };
    let port = host.port()?;
    host.stop_gateway()?;
    let reconnecting = phone.state("reconnecting", stands(DeviceState::Reconnecting))?;
    put(
        out,
        "state-reconnecting.json",
        serde_json::to_vec(&reconnecting)?,
    )?;
    let offline = phone.state("offline", stands(DeviceState::Offline))?;
    put(out, "state-offline.json", serde_json::to_vec(&offline)?)?;
    host.start_gateway(port)?;
    phone.state("connected again", |state| connected(state, device))?;

    let opened = phone.ask(Request::OpenTerminal {
        host: device,
        worktree: project.to_owned(),
    });
    let Ok(Answer::Terminal(record)) = opened else {
        return Err(format!("a new terminal was answered {opened:?}").into());
    };
    let terminal = record.handle;
    phone.act(device, &terminal, Act::Attach { grid: grid(40, 12) })?;
    let link = |up: bool| {
        move |update: &Update| {
            matches!(update, Update::TerminalLink { attached, .. } if *attached == up)
                .then(|| update.clone())
        }
    };
    host.stop_gateway()?;
    let down = phone.until("the terminal's connection down", link(false))?;
    put(out, "update-terminal-down.json", serde_json::to_vec(&down)?)?;
    host.start_gateway(port)?;
    let up = phone.until("the terminal attached again", link(true))?;
    put(out, "update-terminal-up.json", serde_json::to_vec(&up)?)?;
    phone.act(device, &terminal, Act::Detach)
}
