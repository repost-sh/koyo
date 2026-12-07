//! What the phone's core says, captured for the app's unit tests (`phone_host fixtures`): a
//! phone of the core's own joins a host and works its projects, chats and terminals, and each
//! answer, error and update it gives is kept as the C boundary carries it, JSON as serde writes
//! it, and each terminal screen packed beside the core's own reading of it (`packed::unpack`).
//! Requests, and the errors and states no live run gives, are the core's values serialized.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::packed::{Unpacked, unpack};
use koyo_phone::{Act, Answer, Config, DeviceState, Phone, PhoneError, Request, State, Update};
use koyo_term_control::{Handle, Size};
use serde_json::{Value, json};

use crate::host::{Failed, Host, git};

mod lost;
mod made;

/// How long anything waited for may take.
const WAIT: Duration = Duration::from_secs(30);

/// A phone of the core's own, and what it hands the app, read on a channel.
struct Recorder {
    phone: Phone,
    updates: Receiver<Update>,
}

impl Recorder {
    fn start(folder: PathBuf) -> Result<Recorder, Failed> {
        let config = Config::new(folder, "iPhone".parse()?, crate::host::RELEASE.parse()?);
        let (sent, updates) = channel();
        let seed = koyo_gateway_control::random::<32>()?;
        let phone = Phone::start(&seed, config, move |update: &Update| {
            let _ = sent.send(update.clone());
        })?;
        Ok(Recorder { phone, updates })
    }

    /// The answer to `request` as the C boundary gives it.
    fn ask(&self, request: Request) -> Result<Answer, PhoneError> {
        self.phone.request(request)
    }

    /// Updates until one `holds` takes, which it gives.
    fn until<T>(&self, what: &str, holds: impl Fn(&Update) -> Option<T>) -> Result<T, Failed> {
        loop {
            let update = self
                .updates
                .recv_timeout(WAIT)
                .map_err(|error| format!("{what} didn't come within {WAIT:?}: {error}"))?;
            if let Some(found) = holds(&update) {
                return Ok(found);
            }
        }
    }

    /// The first state update where `holds` holds.
    fn state(&self, what: &str, holds: impl Fn(&State) -> bool) -> Result<Update, Failed> {
        self.until(what, |update| match update {
            Update::State(state) if holds(state) => Some(update.clone()),
            _ => None,
        })
    }

    /// `terminal`'s first packed screen where `holds` holds, with the core's reading of it.
    fn screen(
        &self,
        terminal: &Handle,
        what: &str,
        holds: impl Fn(&Unpacked) -> bool,
    ) -> Result<(Vec<u8>, Unpacked), Failed> {
        self.until(what, |update| match update {
            Update::Frame {
                terminal: shown,
                packed,
                ..
            } if shown == terminal => unpack(packed)
                .ok()
                .filter(|read| holds(read))
                .map(|read| (packed.clone(), read)),
            _ => None,
        })
    }

    fn act(&self, host: DeviceId, terminal: &Handle, act: Act) -> Result<(), Failed> {
        let request = Request::Terminal {
            host,
            terminal: terminal.clone(),
            act,
        };
        match self.ask(request)? {
            Answer::Done => Ok(()),
            other => Err(format!("a terminal's act was answered {other:?}").into()),
        }
    }
}

/// Keeps `json`, a value as serde writes it, in `out` as `name`.
fn put(out: &Path, name: &str, json: Vec<u8>) -> Result<(), Failed> {
    std::fs::write(out.join(name), json)?;
    Ok(())
}

/// Keeps a packed screen and the core's reading of it in `out`, as `name`.bin and `name`.json.
fn put_screen(out: &Path, name: &str, (packed, read): &(Vec<u8>, Unpacked)) -> Result<(), Failed> {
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

/// Captures it all in `out`: joining, the host's projects and worktrees, a chat, a terminal,
/// the errors a phone meets, the host lost and found again, and this phone's removal.
pub fn capture(host: &Host, out: &Path) -> Result<(), Failed> {
    std::fs::create_dir_all(out)?;
    let project = host.project("koyo")?;
    let phone = Recorder::start(host.root().join("phone"))?;
    put(
        out,
        "state-alone.json",
        serde_json::to_vec(&phone.state("alone", |state| *state == State::Alone)?)?,
    )?;
    let mut errors = vec![
        phone.ask(Request::Join {
            code: "not a code".to_owned(),
        }),
        phone.ask(Request::Join {
            code: "KOYO:127.0.0.1:1/00000000".to_owned(),
        }),
    ];
    let code = host.code(WAIT)?;
    errors.push(phone.ask(Request::Join { code: wrong(&code) }));
    put(
        out,
        "answer-done.json",
        outcome(&phone.ask(Request::Join { code })).into_bytes(),
    )?;
    let device = host.device()?;
    let member = phone.state("the host connected", |state| connected(state, device))?;
    put(out, "state-member.json", serde_json::to_vec(&member)?)?;
    workspace(host, &phone, out, device, &project)?;
    chats(&phone, out, device, &project)?;
    terminals(host, &phone, out, device, &project)?;
    errors.extend(live_errors(&phone, device));
    errors.extend(made::errors()?.into_iter().map(Err));
    let errors: Vec<String> = errors.iter().map(outcome).collect();
    put(
        out,
        "errors.json",
        format!("[{}]", errors.join(",")).into_bytes(),
    )?;
    put(out, "requests.json", serde_json::to_vec(&made::requests())?)?;
    put(
        out,
        "state-every.json",
        serde_json::to_vec(&made::every_state()?)?,
    )?;
    lost::capture(host, &phone, out, device, &project)?;
    let me = phone.phone.device();
    put(
        out,
        "answer-removed.json",
        outcome(&phone.ask(Request::Remove { device: me })).into_bytes(),
    )?;
    let removed = phone.state("this phone removed", |state| *state == State::Removed)?;
    put(out, "state-removed.json", serde_json::to_vec(&removed)?)
}

/// `code` with other digits, which the host refuses.
fn wrong(code: &str) -> String {
    let (start, digits) = code.split_at(code.len() - 8);
    let other = if digits == "00000000" {
        "11111111"
    } else {
        "00000000"
    };
    format!("{start}{other}")
}

fn connected(state: &State, host: DeviceId) -> bool {
    matches!(state, State::Member { devices, .. } if devices
        .iter()
        .any(|device| device.key == host && device.state == DeviceState::Connected))
}

/// The host's projects followed, and the update a project the host's Mac adds brings; a
/// project's worktrees followed, and the update a new worktree brings.
fn workspace(
    on: &Host,
    phone: &Recorder,
    out: &Path,
    host: DeviceId,
    project: &Path,
) -> Result<(), Failed> {
    put(
        out,
        "answer-projects.json",
        outcome(&phone.ask(Request::Projects { host })).into_bytes(),
    )?;
    on.project("site")?;
    let projects = phone.until("the project the host's Mac added", |update| match update {
        Update::Projects { projects, .. } if projects.len() > 1 => Some(update.clone()),
        _ => None,
    })?;
    put(out, "update-projects.json", serde_json::to_vec(&projects)?)?;
    let follow = Request::Follow {
        host,
        project: project.to_owned(),
    };
    put(
        out,
        "answer-listing.json",
        outcome(&phone.ask(follow)).into_bytes(),
    )?;
    let side = project.with_file_name("koyo-side");
    let side_text = side.display().to_string();
    git(
        project,
        &["worktree", "add", "-q", "-b", "side", &side_text],
    )?;
    let worktrees = phone.until("the new worktree", |update| match update {
        Update::Worktrees { followed, .. } if followed.worktrees.len() > 1 => Some(update.clone()),
        _ => None,
    })?;
    put(
        out,
        "update-worktrees.json",
        serde_json::to_vec(&worktrees)?,
    )
}

/// A chat made, listed, opened, said something to and shown work, then stopped and closed.
fn chats(phone: &Recorder, out: &Path, host: DeviceId, project: &Path) -> Result<(), Failed> {
    let cwd = project.display().to_string();
    let made = phone.ask(Request::CreateThread { host, cwd });
    put(out, "answer-thread.json", outcome(&made).into_bytes())?;
    let Ok(Answer::Thread(thread)) = made else {
        return Err(format!("a new chat was answered {made:?}").into());
    };
    let thread = thread.id;
    put(
        out,
        "answer-threads.json",
        outcome(&phone.ask(Request::Threads { host })).into_bytes(),
    )?;
    let open = Request::OpenThread {
        host,
        thread: thread.clone(),
    };
    put(
        out,
        "answer-opened.json",
        outcome(&phone.ask(open)).into_bytes(),
    )?;
    for (text, name) in [
        ("Is it on?", "update-thread-said.json"),
        ("Show your work, please", "update-thread-work.json"),
    ] {
        let send = Request::Send {
            host,
            thread: thread.clone(),
            text: text.to_owned(),
            files: Vec::new(),
        };
        phone.ask(send)?;
        let said = format!("You said: {text}");
        let answered = phone.until("the agent's answer", |update| match update {
            Update::Thread { thread: view, .. }
                if view
                    .items
                    .iter()
                    .any(|item| item.body.text() == Some(&said))
                    && view.runs.iter().all(|run| !run.status.is_live()) =>
            {
                Some(update.clone())
            }
            _ => None,
        })?;
        put(out, name, serde_json::to_vec(&answered)?)?;
    }
    let stop = Request::Stop {
        host,
        thread: thread.clone(),
    };
    put(
        out,
        "answer-stopped.json",
        outcome(&phone.ask(stop)).into_bytes(),
    )?;
    put(
        out,
        "answer-left.json",
        outcome(&phone.ask(Request::LeaveThread {
            host,
            thread: thread.clone(),
        }))
        .into_bytes(),
    )?;
    put(
        out,
        "answer-closed.json",
        outcome(&phone.ask(Request::CloseThread { host, thread })).into_bytes(),
    )?;
    put(
        out,
        "answer-threads-closed.json",
        outcome(&phone.ask(Request::Threads { host })).into_bytes(),
    )?;
    let followed = phone.until("the chats' list without the one closed", |update| {
        matches!(update, Update::Threads { threads, .. }
            if threads.iter().all(|listed| !listed.tab_open))
        .then(|| update.clone())
    })?;
    put(out, "update-threads.json", serde_json::to_vec(&followed)?)
}

fn grid(cols: u16, rows: u16) -> Size {
    Size {
        cols,
        rows,
        cell_width_px: 8,
        cell_height_px: 16,
    }
}

/// A terminal opened, listed, attached, typed into, styled, and seen by a second phone at the
/// first one's size.
fn terminals(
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
        code: host.code(WAIT)?,
    })?;
    second.state("the second phone connected", |state| {
        connected(state, device)
    })?;
    second.act(device, &terminal, Act::Attach { grid: grid(60, 20) })?;
    let led = second.screen(&terminal, "a screen led elsewhere", |read| {
        read.flags & koyo_phone::packed::LEADS_ELSEWHERE != 0
    })?;
    put_screen(out, "frame-led-elsewhere", &led)?;
    phone.act(device, &terminal, Act::Close { force: true })?;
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

/// The errors a live phone meets past joining: a host it doesn't know, a terminal it didn't
/// attach, a key with no name.
fn live_errors(phone: &Recorder, host: DeviceId) -> Vec<Result<Answer, PhoneError>> {
    let nobody = DeviceId::from_bytes([9; 32]);
    let elsewhere = Handle("term_not_attached".to_owned());
    vec![
        phone.ask(Request::Projects { host: nobody }),
        phone.ask(Request::Terminal {
            host,
            terminal: elsewhere.clone(),
            act: Act::Type {
                text: "x".to_owned(),
            },
        }),
        phone.ask(Request::Terminal {
            host,
            terminal: elsewhere,
            act: Act::Key {
                key: "no-such-key".to_owned(),
            },
        }),
    ]
}
