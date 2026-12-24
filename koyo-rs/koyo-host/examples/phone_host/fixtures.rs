//! What the phone's core says, captured for the app's unit tests (`phone_host fixtures`): a
//! phone of the core's own joins a host and works its home, its projects, chats, terminals and its
//! Mac's layout, and each
//! answer, error and update it gives is kept as the C boundary carries it, JSON as serde writes
//! it, and each terminal screen as the frames packed since the terminal was attached, beside the
//! core's own reading of them (`packed::unpack`).
//! Requests, and the errors and states no live run gives, are the core's values serialized.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::packed::{Unpacked, unpack};
use koyo_phone::{Act, Answer, Config, DeviceState, Phone, PhoneError, Request, State, Update};
use koyo_term_control::Handle;

use crate::host::{Failed, Host};

mod chats;
mod home;
mod layouts;
mod lost;
mod made;
mod made_home;
mod pictures;
mod projects;
mod terminals;
mod worktrees;

/// How long anything waited for may take.
const WAIT: Duration = Duration::from_secs(30);
/// How long the fixture phone waits to redial a host after a disconnect, matching `tests/phone`.
const HEARTBEAT: Duration = Duration::from_millis(250);

/// A terminal's frames as packed since it was attached, and the screen they read as.
type Screen = (Vec<Vec<u8>>, Unpacked);

/// A phone of the core's own, and what it hands the app, read on a channel; and each
/// terminal's screen by its handle, every frame read over the one before as it comes.
struct Recorder {
    phone: Phone,
    updates: Receiver<Update>,
    screens: Arc<Mutex<HashMap<String, Screen>>>,
}

impl Recorder {
    fn start(folder: PathBuf) -> Result<Recorder, Failed> {
        let mut config = Config::new(folder, "iPhone".parse()?, crate::build()?);
        config.heartbeat = HEARTBEAT;
        let (sent, updates) = channel();
        let screens: Arc<Mutex<HashMap<String, Screen>>> = Arc::default();
        let shown = Arc::clone(&screens);
        let seed = koyo_gateway_control::random::<32>()?;
        let phone = Phone::start(&seed, config, move |update: &Update| {
            if let Update::Frame {
                terminal, packed, ..
            } = update
                && let Ok(mut screens) = shown.lock()
            {
                let before = screens.remove(&terminal.0);
                let read = unpack(packed, before.as_ref().map(|(_, read)| read));
                if let Ok(read) = read {
                    let mut frames = before.map(|(frames, _)| frames).unwrap_or_default();
                    if read.changed.len() == usize::from(read.rows) {
                        frames.clear();
                    }
                    frames.push(packed.clone());
                    screens.insert(terminal.0.clone(), (frames, read));
                }
            }
            let _ = sent.send(update.clone());
        })?;
        Ok(Recorder {
            phone,
            updates,
            screens,
        })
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

    /// `terminal`'s first screen where `holds` holds: the frames that make it, from the last
    /// that carried every row, with the core's reading of them.
    fn screen(
        &self,
        terminal: &Handle,
        what: &str,
        holds: impl Fn(&Unpacked) -> bool,
    ) -> Result<Screen, Failed> {
        self.until(what, |update| match update {
            Update::Frame {
                terminal: shown, ..
            } if shown == terminal => (self.screens.lock().ok())
                .and_then(|screens| screens.get(&terminal.0).cloned())
                .filter(|(_, read)| holds(read)),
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

/// Captures it all in `out`: joining, the host's projects and worktrees, a worktree made and
/// deleted, a chat, a terminal, the Mac's layout, settings and look, the errors a phone meets,
/// the host lost and found again, and this phone's removal.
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
    let code = format!("{:#}", host.code(WAIT)?);
    errors.push(phone.ask(Request::Join { code: wrong(&code) }));
    put(
        out,
        "answer-done.json",
        outcome(&phone.ask(Request::Join { code })).into_bytes(),
    )?;
    let device = host.device()?;
    let member = phone.state("the host connected", |state| connected(state, device))?;
    put(out, "state-member.json", serde_json::to_vec(&member)?)?;
    let listed = projects::capture(host, &phone, out, device, &project)?;
    let main = |listed: &&koyo_phone::Project| {
        (listed.worktrees.iter()).any(|worktree| worktree.checkout.path == project)
    };
    let listed = listed.iter().find(main).ok_or("the home hasn't the host's project")?;
    worktrees::capture(&phone, out, device, (&project, listed))?;
    let (thread, terminal, alone) = home::capture(&phone, out, device, &project)?;
    chats::capture(&phone, out, device, (&project, thread))?;
    terminals::capture(host, &phone, out, device, &terminal.handle)?;
    let checkout = (listed.worktrees.iter())
        .find(|worktree| worktree.checkout.path == project)
        .map(|worktree| worktree.checkout.id.clone())
        .ok_or("the home hasn't the project's main checkout")?;
    let placed = (project.as_path(), &checkout, &listed.key);
    errors.extend(layouts::capture(host, &phone, out, device, placed)?);
    errors.extend(live_errors(&phone, device));
    errors.extend(made::errors().into_iter().map(Err));
    let errors: Vec<String> = errors.iter().map(outcome).collect();
    put(
        out,
        "errors.json",
        format!("[{}]", errors.join(",")).into_bytes(),
    )?;
    put(out, "update-checkout.json", serde_json::to_vec(&made::checkout())?)?;
    put(out, "update-home-made.json", serde_json::to_vec(&made_home::home(&alone)?)?)?;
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

/// The errors a live phone meets past joining: a host it doesn't know, a terminal it didn't
/// attach, a key with no name.
fn live_errors(phone: &Recorder, host: DeviceId) -> Vec<Result<Answer, PhoneError>> {
    let nobody = DeviceId::from_bytes([9; 32]);
    let elsewhere = Handle("term_not_attached".to_owned());
    vec![
        phone.ask(Request::Home { host: nobody }),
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
