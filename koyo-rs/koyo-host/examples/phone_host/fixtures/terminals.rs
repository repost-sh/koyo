//! A terminal through the phone (`phone_host fixtures`): opened, listed, attached, typed into,
//! styled, seen by a second phone, and closed; each screen kept packed beside the core's own
//! reading of it (`packed::unpack`).

use std::path::Path;

use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::packed::Unpacked;
use koyo_phone::{Act, Answer, Request, Update};
use koyo_term_control::Size;
use serde_json::{Value, json};

use super::{Recorder, Screen, WAIT, connected, put};
use crate::host::{Failed, Host};

/// Keeps a screen's frames and the core's reading of them in `out`: `name`.bin the frames in
/// turn, each a `u32` little-endian length and its bytes, and `name`.json the reading.
fn put_screen(out: &Path, name: &str, (frames, read): &Screen) -> Result<(), Failed> {
    let mut packed = Vec::new();
    for frame in frames {
        packed.extend_from_slice(&u32::try_from(frame.len())?.to_le_bytes());
        packed.extend_from_slice(frame);
    }
    std::fs::write(out.join(format!("{name}.bin")), packed)?;
    put(
        out,
        &format!("{name}.json"),
        serde_json::to_vec(&reading(read))?,
    )
}

/// The core's reading of a packed screen, as JSON the app's test compares its own with.
fn reading(read: &Unpacked) -> Value {
    let lines: Vec<Value> = (read.lines.iter())
        .map(|row| {
            let runs: Vec<Value> = (row.runs.iter())
                .map(|run| {
                    let cells: Vec<Value> = (run.cells.iter())
                        .map(|cell| json!({ "wide": cell.wide, "text": cell.text }))
                        .collect();
                    json!({
                        "first": run.first,
                        "foreground": run.foreground,
                        "background": run.background,
                        "underline_color": run.underline_color,
                        "underline": run.underline,
                        "attributes": run.attributes,
                        "cells": cells,
                    })
                })
                .collect();
            json!({ "flags": row.flags, "runs": runs })
        })
        .collect();
    json!({
        "host": read.host.to_string(),
        "terminal": read.terminal,
        "sequence": read.sequence,
        "cols": read.cols,
        "rows": read.rows,
        "flags": read.flags,
        "foreground": read.foreground,
        "background": read.background,
        "cursor_color": read.cursor_color,
        "cursor": read.cursor.map(|cursor| json!({
            "col": cursor.col,
            "row": cursor.row,
            "shape": cursor.shape,
            "flags": cursor.flags,
        })),
        "title": read.title,
        "text": read.text(),
        "lines": lines,
    })
}

pub(super) fn grid(cols: u16, rows: u16) -> Size {
    Size {
        cols,
        rows,
        cell_width_px: 8,
        cell_height_px: 16,
    }
}

/// A terminal opened, listed, attached, typed into, styled, and seen by a second phone at the
/// first one's size.
pub fn capture(
    host: &Host,
    phone: &Recorder,
    out: &Path,
    device: DeviceId,
    project: &Path,
) -> Result<(), Failed> {
    let open = Request::OpenTerminal {
        host: device,
        worktree: project.to_owned(),
    };
    let opened = phone.ask(open);
    put(out, "answer-terminal.json", outcome(&opened).into_bytes())?;
    let Ok(Answer::Terminal(record)) = opened else {
        return Err(format!("a new terminal was answered {opened:?}").into());
    };
    let terminal = record.handle;
    let list = Request::Terminals {
        host: device,
        worktree: Some(project.to_owned()),
    };
    put(
        out,
        "answer-terminals.json",
        outcome(&phone.ask(list)).into_bytes(),
    )?;
    phone.act(device, &terminal, Act::Attach { grid: grid(40, 12) })?;
    phone.act(
        device,
        &terminal,
        Act::Type {
            text: "echo koyo-fixture".to_owned(),
        },
    )?;
    phone.act(
        device,
        &terminal,
        Act::Key {
            key: "enter".to_owned(),
        },
    )?;
    let echoed = phone.screen(&terminal, "the echo", |read| {
        read.text().lines().any(|line| line == "koyo-fixture")
    })?;
    put_screen(out, "frame-echo", &echoed)?;
    let styled = "printf '\\033[1;31mred\\033[0m \\033[44mblue\\033[0m \\033[4:3mcurly\\033[0m \
                  \\346\\274\\242\\345\\255\\227 \\033[7minverse\\033[0m\\n'\n";
    phone.act(
        device,
        &terminal,
        Act::Type {
            text: styled.to_owned(),
        },
    )?;
    let shown = phone.screen(&terminal, "the styled line", |read| {
        read.text()
            .lines()
            .any(|line| line.starts_with("red blue curly"))
    })?;
    put_screen(out, "frame-styles", &shown)?;
    let second = Recorder::start(host.root().join("second"))?;
    second.ask(Request::Join {
        code: format!("{:#}", host.code(WAIT)?),
    })?;
    second.state("the second phone connected", |state| {
        connected(state, device)
    })?;
    second.act(device, &terminal, Act::Attach { grid: grid(60, 20) })?;
    phone.act(device, &terminal, Act::Lead)?;
    let led = second.screen(&terminal, "a screen led elsewhere", |read| {
        read.flags & koyo_phone::packed::LEADS_ELSEWHERE != 0
    })?;
    put_screen(out, "frame-led-elsewhere", &led)?;
    phone.act(device, &terminal, Act::Close)?;
    let closed = second.until("the terminal closed on the other phone", |update| {
        matches!(update, Update::TerminalClosed { .. }).then(|| update.clone())
    })?;
    put(
        out,
        "update-terminal-closed.json",
        serde_json::to_vec(&closed)?,
    )?;
    let listed = phone.until("the terminals' list without the one closed", |update| {
        matches!(update, Update::Terminals { terminals, .. }
            if !terminals.iter().any(|listed| listed.record.handle == terminal))
        .then(|| update.clone())
    })?;
    put(out, "update-terminals.json", serde_json::to_vec(&listed)?)
}
