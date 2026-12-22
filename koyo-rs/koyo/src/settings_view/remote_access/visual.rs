//! Settings → Remote access drawn as the app draws it, with a stand-in for the gateway's feed
//! (`crate::remote_access::stand_in`): off; on with no Tailscale; on and alone; on among three
//! devices, one connected, one offline, one that needs a newer Koyo with Update beside it, light
//! and dark; that one updating, and failed to; the question when its update would end its
//! terminals and chats; Servers over SSH in a build that adds none, and Add Server over SSH
//! asking; then, the command copied and again under the terminal that ran it, waiting for the
//! server to join; preparing it for Cloud, storage made and the network being checked, then the
//! base being built; not ready, its containers cut off at the network check, with the firewall's
//! lines; and ready for Cloud, its green check; Add Device showing a code, light and dark; Join
//! with a code that didn't work, and with an address that didn't answer and why. Saved as PNGs in `.artifacts/qa/remote-access/`:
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
use koyo_gateway_control::update::{Step, Terminal};
use koyo_gateway_control::{Code, CodeId, DeviceId, Snapshot};
use koyo_host::remote::{Held, NotJoined};
use koyo_workspace_control::{Check, Cloud, Readiness, Unready};

use super::join::JoinDialog;
use super::why::Why;
use super::add_host::{self, AddHost};
use super::{add_device, join, update, why};
use crate::modal;
use crate::navigation::SettingsPage;
use crate::place::HostId;
use crate::remote_access::enrolment::{Adds, Stage};
use crate::remote_access::{self, Updating, stand_in};
use crate::theme::{UseDarkTheme, UseLightTheme};
use crate::visual::{Drawn, Result};
use crate::workspace_service;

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
        stand_in::adds(&access, Adds::Servers, cx);
        shell.update(cx, |shell, cx| {
            let (by, page) = (shell.win, Some(SettingsPage::RemoteAccess));
            (shell.shared).update(cx, |shared, cx| shared.open_settings_page(by, page, cx));
        });
    });
    let mut saved = vec![drawn.save("off.png")?];
    for (snapshot, name) in [
        (stand_in::no_tailscale()?, "no-tailscale.png"),
        (stand_in::alone()?, "alone.png"),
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

/// The device of another build updating, then failed to update, then asking whether to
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
            title: "build".to_owned(),
            folder: "/home/felipe/koyo".to_owned(),
        }],
        chats: vec!["Fix the login".to_owned()],
    };
    over(drawn, |window, cx| update::ask(studio, &held, window, cx))?;
    saved.push(drawn.save_dialog("update-ask.png")?);
    drawn.cx.update(modal::close);
    Ok(saved)
}

/// Servers over SSH as a build that carries no Koyo for Linux says it; then Add Server over SSH
/// asking for the destination; then, the command copied and again under the terminal that ran
/// it, waiting for the server to join, preparing it for Cloud at the network check and at the
/// base, not ready at the network check, and ready for Cloud.
fn add_host(drawn: &mut Drawn) -> Result<Vec<PathBuf>> {
    let access = drawn.cx.update(|cx| remote_access::remote_access(cx));
    drawn.cx.update(|cx| stand_in::adds(&access, Adds::None, cx));
    let mut saved = vec![drawn.save("servers-none.png")?];
    drawn.cx.update(|cx| stand_in::adds(&access, Adds::Servers, cx));
    over(drawn, add_host::open)?;
    drawn.draw()?;
    let sheet = (drawn.cx.read(modal::current::<AddHost>)).ok_or("Add Server didn't open")?;
    let sheet_window = (drawn.cx.read(modal::window)).ok_or("Add Server has no window")?;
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
    let code = CodeId::new().map_err(|error| error.to_string())?;
    let heard = Stage::Heard {
        device,
        name: "buildbox".to_owned(),
        joined: true,
        waits_for_login: false,
        looked: true,
    };
    let stages = cloud_stages(&Stage::started("felipe@buildbox", code, true), &heard);
    for over_terminal in [false, true] {
        (drawn.cx)
            .update_window(sheet_window, |_, window, cx| {
                sheet.update(cx, |sheet, cx| {
                    if over_terminal {
                        sheet.show_frame(window, cx);
                    } else {
                        sheet.copied("felipe@buildbox", code, window, cx);
                    }
                });
            })
            .map_err(|error| error.to_string())?;
        for (stage, readiness, name) in stages.clone() {
            drawn.cx.update(|cx| {
                told(device, readiness, cx);
                sheet.update(cx, |sheet, cx| {
                    sheet.stage = stage;
                    cx.notify();
                });
            });
            let terminal = if over_terminal { "-over-terminal" } else { "" };
            saved.push(drawn.save_dialog(&format!("add-host-{name}{terminal}.png"))?);
        }
    }
    drawn.cx.update(modal::close);
    Ok(saved)
}

/// The stages Add Server's sheet is drawn at, from `started`, waiting for the server, then
/// `heard`, the server answered, with Cloud there as each says, and the picture's name.
fn cloud_stages(started: &Stage, heard: &Stage) -> Vec<(Stage, Readiness, &'static str)> {
    use koyo_workspace_control::Step;
    let storage = Step::Storage {
        size: 260_400_000_000,
        left: 20_000_000_000,
    };
    let preparing = |done: &[Step], step| Readiness::Preparing {
        done: done.to_vec(),
        step: Some(step),
    };
    let cut_off = Readiness::NotReady {
        reason: Unready::NoNetwork {
            bridge: "koyobr0".to_owned(),
            failed: Check::Address,
        },
        done: vec![storage],
        failed: Some(Step::Network),
    };
    vec![
        (started.clone(), Readiness::Ready, "waiting"),
        (heard.clone(), preparing(&[storage], Step::Network), "preparing"),
        (heard.clone(), preparing(&[storage, Step::Network], Step::Base), "base"),
        (heard.clone(), cut_off, "not-ready"),
        (heard.clone(), Readiness::Ready, "ready"),
    ]
}

/// The app heard Cloud on the server `device` stand as `readiness` says.
fn told(device: DeviceId, readiness: Readiness, cx: &mut gpui_kit::App) {
    let cloud = Cloud {
        incus: Some("6.0.4".to_owned()),
        pool: None,
        readiness,
    };
    workspace_service::told_cloud(HostId::Member(device), cloud, cx);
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
        id: CodeId::new().map_err(|error| error.to_string())?,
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
