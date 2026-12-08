//! Settings → Remote access drawn as the app draws it, with a stand-in for the gateway's feed
//! (`crate::remote_access::stand_in`): off; on with no Tailscale; on and alone; on among three
//! devices, one connected, one offline, one that needs a newer Koyo with Update beside it, light
//! and dark; that one updating, and failed to; the question when its update would end its
//! terminals and chats; Hosts over SSH in a build that adds Macs alone, one that adds a Linux
//! computer alone and one that adds none, and Add Host over SSH asking, waiting, with an agent to
//! sign in and ready, its green check alone and over its terminal; Add Device showing
//! a code, light and dark; Join with a code that didn't work, and with an address that didn't
//! answer and why. Saved as PNGs in `.artifacts/qa/remote-access/`:
//!
//! ```sh
//! Q=$PWD/.artifacts/qa/remote-access
//! mkdir -p $Q/config $PWD/.artifacts/r/tmp &&
//!   KOYO_CONFIG_DIR=$Q/config KOYO_DATA_DIR=$PWD/.artifacts/r KOYO_LOG_DIR=$PWD/.artifacts/r/logs \
//!   TMPDIR=$PWD/.artifacts/r/tmp \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-remote-access
//! ```

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use gpui_kit::{Action, AnyWindowHandle};
use koyo_daemon::harnesses::{Harness, NotOnHosts};
use koyo_gateway_control::update::{Step, Terminal};
use koyo_gateway_control::{Code, DeviceId, Snapshot};
use koyo_host::remote::{Held, NotJoined};

use super::join::JoinDialog;
use super::why::Why;
use super::add_host::{self, AddHost};
use super::{add_device, join, update, why};
use crate::modal;
use crate::navigation::SettingsPage;
use crate::remote_access::enrolment::{Adds, Agent, Stage, Stands};
use crate::remote_access::{self, Updating, stand_in};
use crate::theme::{UseDarkTheme, UseLightTheme};
use crate::updates::Unreleased;
use crate::visual::{Drawn, Result};

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/remote-access";

/// Draws the pictures and says where they are, or why it couldn't.
pub fn run() -> ExitCode {
    crate::visual::run(draw)
}

fn draw() -> Result<Vec<String>> {
    let mut drawn = Drawn::open_in(OUT)?;
    let (shell, access) = (
        drawn.shell.clone(),
        drawn.cx.update(|cx| remote_access::remote_access(cx)),
    );
    drawn.cx.update(|cx| {
        stand_in::off(&access, cx);
        stand_in::adds(&access, Adds::Any, cx);
        shell.update(cx, |shell, cx| {
            shell.open_settings_page(Some(SettingsPage::RemoteAccess), cx);
        });
    });
    let mut saved = vec![drawn.save("off.png")?];
    for (snapshot, name) in [
        (stand_in::no_tailscale(), "no-tailscale.png"),
        (stand_in::alone(), "alone.png"),
        (stand_in::among_three()?, "devices.png"),
    ] {
        saved.push(fed(&mut drawn, &snapshot, name)?);
    }
    drawn.cx.update(|cx| cx.dispatch_action(&UseDarkTheme));
    saved.push(drawn.save("devices-dark.png")?);
    drawn.cx.update(|cx| cx.dispatch_action(&UseLightTheme));
    saved.extend(updating(&mut drawn)?);
    saved.extend(add_host(&mut drawn)?);
    let themes: [(&dyn Action, &str); 2] = [
        (&UseDarkTheme, "add-device-dark.png"),
        (&UseLightTheme, "add-device.png"),
    ];
    for (theme, name) in themes {
        drawn.cx.update(|cx| cx.dispatch_action(theme));
        saved.push(add_device(&mut drawn, name)?);
    }
    saved.extend(join(&mut drawn)?);
    Ok((saved.iter())
        .map(|path| format!("saved {}", path.display()))
        .collect())
}

/// The page as the feed says `snapshot`, saved as `name`.
fn fed(drawn: &mut Drawn, snapshot: &Snapshot, name: &str) -> Result<PathBuf> {
    drawn
        .cx
        .update(|cx| remote_access::took(Some(snapshot), cx));
    drawn.save(name)
}

/// The device that needs a newer Koyo updating, then failed to update, then asking whether to
/// update though it ends a terminal and a chat at work; and the list as it was.
fn updating(drawn: &mut Drawn) -> Result<Vec<PathBuf>> {
    let three = stand_in::among_three()?;
    let studio = three.members[0].clone();
    let access = drawn.cx.update(|cx| remote_access::remote_access(cx));
    let mut saved = Vec::new();
    let states = [
        (
            Updating::Step(Step::Downloading { received: 2, of: 5 }),
            "updating.png",
        ),
        (
            Updating::Failed("Koyo is open on that Mac. Update it there.".to_owned()),
            "update-failed.png",
        ),
    ];
    for (updating, name) in states {
        let device = studio.device;
        drawn
            .cx
            .update(|cx| stand_in::updating(&access, device, updating, cx));
        saved.push(drawn.save(name)?);
    }
    let held = Held {
        terminals: vec![Terminal {
            name: "build".to_owned(),
            folder: "/home/felipe/koyo".to_owned(),
        }],
        chats: vec!["Fix the login".to_owned()],
    };
    over(drawn, |window, cx| update::ask(studio, &held, window, cx))?;
    saved.push(drawn.save_dialog("update-ask.png")?);
    drawn.cx.update(modal::close);
    Ok(saved)
}

/// Hosts over SSH as a build with no Linux release, an unreleased one that carries one, and an
/// unreleased one that carries none say it; then Add Host over SSH asking for the destination,
/// waiting for the host to join, with an agent not signed in on a Mac that waits for a login
/// after a restart, and ready, the command copied and then over the terminal that ran it.
fn add_host(drawn: &mut Drawn) -> Result<Vec<PathBuf>> {
    let access = drawn.cx.update(|cx| remote_access::remote_access(cx));
    let mut saved = Vec::new();
    for (adds, name) in [
        (Adds::Macs, "hosts-macs.png"),
        (Adds::Linux(Unreleased::NoFeed), "hosts-linux.png"),
        (Adds::None(Unreleased::NoFeed), "hosts-none.png"),
    ] {
        drawn.cx.update(|cx| stand_in::adds(&access, adds, cx));
        saved.push(drawn.save(name)?);
    }
    drawn.cx.update(|cx| stand_in::adds(&access, Adds::Any, cx));
    over(drawn, add_host::open)?;
    drawn.draw()?;
    let sheet = (drawn.cx.read(modal::current::<AddHost>)).ok_or("Add Host didn't open")?;
    let sheet_window = (drawn.cx.read(modal::window)).ok_or("Add Host has no window")?;
    (drawn.cx)
        .update_window(sheet_window, |_, window, cx| {
            sheet.update(cx, |sheet, cx| {
                (sheet.destination).update(cx, |field, cx| {
                    field.set_value("felipe@buildbox", window, cx);
                });
            });
        })
        .map_err(|error| error.to_string())?;
    saved.push(drawn.save_dialog("add-host.png")?);
    let device = DeviceId::from_bytes([4; 32]);
    let agent = |harness, version: &str, stands| Agent {
        harness,
        version: version.to_owned(),
        stands,
    };
    let agents = vec![
        agent(Harness::Claude, "2.1.3", Stands::Installing),
        agent(Harness::Antigravity, "1.2.0", Stands::NotOnHosts(NotOnHosts::NoVersion)),
        agent(Harness::Gemini, "0.20.0", Stands::NotOnHosts(NotOnHosts::UpdatesItself)),
        agent(Harness::Opencode, "2.4.3", Stands::Installed),
    ];
    let mut ready = agents.clone();
    ready[0].stands = Stands::Installed;
    let stages = [
        (Stage::started("felipe@buildbox", true), "add-host-waiting.png"),
        (
            Stage::Agents {
                device,
                name: "buildbox".to_owned(),
                agents,
                waits_for_login: true,
            },
            "add-host-agents.png",
        ),
        (
            Stage::Ready {
                device,
                name: "buildbox".to_owned(),
                agents: ready,
                waits_for_login: false,
            },
            "add-host-ready.png",
        ),
    ];
    for (stage, name) in stages {
        drawn.cx.update(|cx| {
            sheet.update(cx, |sheet, cx| {
                sheet.stage = stage;
                cx.notify();
            });
        });
        saved.push(drawn.save_dialog(name)?);
    }
    (drawn.cx)
        .update_window(sheet_window, |_, window, cx| {
            sheet.update(cx, |sheet, cx| sheet.show_frame(window, cx));
        })
        .map_err(|error| error.to_string())?;
    saved.push(drawn.save_dialog("add-host-ready-over-terminal.png")?);
    drawn.cx.update(modal::close);
    Ok(saved)
}

/// Runs `act` over the window, as a click there does.
fn over(
    drawn: &mut Drawn,
    act: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App),
) -> Result<()> {
    let window: AnyWindowHandle = drawn.window;
    (drawn.cx)
        .update_window(window, |_, window, cx| act(window, cx))
        .map_err(|error| error.to_string())
}

/// Add Device showing a code, saved as `name`.
fn add_device(drawn: &mut Drawn, name: &str) -> Result<PathBuf> {
    let code = Code {
        address: stand_in::address(),
        secret: "4821 9937".parse()?,
        lifetime: Duration::from_mins(5),
    };
    over(drawn, |window, cx| add_device::open(&code, window, cx))?;
    let saved = drawn.save_dialog(name);
    drawn.cx.update(modal::close);
    saved
}

/// Join with the spec's address and a code that didn't work; then with an address that didn't
/// answer, and why, its rule shown.
fn join(drawn: &mut Drawn) -> Result<Vec<PathBuf>> {
    over(drawn, join::open)?;
    drawn.draw()?;
    let dialog = (drawn.cx.read(modal::current::<JoinDialog>)).ok_or("Join didn't open")?;
    let dialog_window = (drawn.cx.read(modal::window)).ok_or("Join has no window")?;
    let refuse = |drawn: &mut Drawn, address: &str, code: &str, refused: NotJoined| {
        (drawn.cx).update_window(dialog_window, |_, window, cx| {
            dialog.update(cx, |dialog, cx| {
                for (field, typed) in [(&dialog.address, address), (&dialog.code, code)] {
                    field.update(cx, |field, cx| field.set_value(typed, window, cx));
                }
                dialog.refused = Some(refused);
                cx.notify();
            });
        })
    };
    refuse(drawn, "100.101.102.103", "4821 9938", NotJoined::Code).map_err(|e| e.to_string())?;
    let mut saved = vec![drawn.save_dialog("join-refused.png")?];
    let unreachable = NotJoined::Unreachable(stand_in::address());
    refuse(drawn, "100.101.102.103", "4821 9937", unreachable).map_err(|e| e.to_string())?;
    saved.push(drawn.save_dialog("join-unreachable.png")?);
    over(drawn, |window, cx| why::open(stand_in::address(), window, cx))?;
    drawn.draw()?;
    let why = (drawn.cx.read(modal::current::<Why>)).ok_or("Why? didn't open")?;
    drawn.cx.update(|cx| {
        why.update(cx, |why, cx| {
            why.rule_shown = true;
            cx.notify();
        });
    });
    saved.push(drawn.save_dialog("why.png")?);
    drawn.cx.update(modal::close);
    Ok(saved)
}
