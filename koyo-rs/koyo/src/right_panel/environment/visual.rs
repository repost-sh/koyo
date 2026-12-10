//! Cloud's progress as the app draws it (`docs/cloud.md` 6.1, 6.3): a worktree's row in the
//! sidebar while its container is made, the step under way turning beside it; and the Environment
//! panel at its width, reading `.koyo/` beside a spinner, a save under way, the steps it took
//! checked and the one it's at turning, then one that failed, an X on the save and on the step that failed, what failed and its output
//! under them, with **Send to Agent**. Saved as PNGs in `.artifacts/qa/environment/`:
//!
//! ```sh
//! Q=$PWD/.artifacts/qa/environment && mkdir -p $Q/tmp &&
//!   KOYO_CONFIG_DIR=$Q/config KOYO_DATA_DIR=$Q/data KOYO_LOG_DIR=$Q/logs TMPDIR=$Q/tmp \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-environment
//! ```

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    VisualTestAppContext, Window, div, px, size,
};
use koyo_agent::protocol::ids::ThreadId;
use koyo_workspace_control::{
    ContainerState, ContainerStep, Environment, KoyoScripts, Read, Save, SaveStep, WorktreeId,
    Written,
};

use super::{Agent, EnvironmentPanel, Place};
use crate::place::Seat;
use crate::theme::{self, ENVIRONMENT_WIDTH, card::island};
use crate::visual::{Drawn, Result, out_dir};

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/environment";
/// How high the panel is drawn.
const HEIGHT: f32 = 560.;

pub fn run() -> ExitCode {
    crate::visual::run(draw)
}

fn draw() -> Result<Vec<String>> {
    let mut saved = vec![making()?];
    saved.extend(panel()?);
    Ok((saved.iter())
        .map(|path| format!("saved {}", path.display()))
        .collect())
}

/// This checkout's row in the sidebar while its container is made, at installing its
/// dependencies.
fn making() -> Result<PathBuf> {
    let mut drawn = Drawn::open_on_checkout(OUT, &[])?;
    let shell = drawn.shell.clone();
    drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            if let Some(unit) = shell.workspace.branch_mut() {
                unit.container = Some(ContainerState::Working {
                    step: ContainerStep::Install,
                });
            }
            cx.notify();
        });
    });
    drawn.save("worktree-making.png")
}

/// The panel reading `.koyo/`; saving, at `start`, its environment and container made and its
/// dependencies installed; then failed at install, after its environment and container.
fn panel() -> Result<Vec<PathBuf>> {
    let out = out_dir(OUT)?;
    let platform = gpui_kit::platform::current_platform(false);
    let mut cx =
        VisualTestAppContext::with_asset_source(platform, Arc::new(gpui_kit::assets::AllAssets));
    cx.update(crate::test_support::init);
    let made = vec![SaveStep::Environment, SaveStep::Container];
    let saving = Save::Saving {
        done: [made.as_slice(), &[SaveStep::Install]].concat(),
        step: SaveStep::Start,
    };
    let failed = Save::Failed {
        done: made,
        step: SaveStep::Install,
        detail: "install exited with 1".to_owned(),
        output: "ERR_PNPM_NO_LOCKFILE  Cannot install with \"frozen-lockfile\" because \
                 pnpm-lock.yaml is absent"
            .to_owned(),
    };
    let mut saved = Vec::new();
    let states = [
        (None, "environment-reading.png"),
        (Some(saving), "environment-saving.png"),
        (Some(failed), "environment-failed.png"),
    ];
    for (save, name) in states {
        let window = cx
            .open_offscreen_window(size(px(ENVIRONMENT_WIDTH), px(HEIGHT)), |window, cx| {
                let stage = cx.new(|cx| Stage::new(save, cx));
                cx.new(|cx| Root::new(stage, window, cx))
            })
            .map_err(|error| error.to_string())?;
        cx.run_until_parked();
        (cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx)))
            .map_err(|error| error.to_string())?;
        let image = (cx.capture_screenshot(window.into())).map_err(|error| error.to_string())?;
        let path = out.join(name);
        image.save(&path).map_err(|error| error.to_string())?;
        saved.push(path);
    }
    Ok(saved)
}

/// The panel on an island as the right panel holds it, of monorepo's environment set up on
/// `koyo/environment`, written, its save as `save` says, its agent done; or, with no save, before
/// it has read `.koyo/`.
struct Stage {
    panel: Entity<EnvironmentPanel>,
}

impl Stage {
    fn new(save: Option<Save>, cx: &mut Context<Self>) -> Stage {
        let written = Written {
            tree: "4b825dc6".into(),
            scripts: Read::Read(KoyoScripts {
                install: Some("pnpm install --frozen-lockfile".into()),
                start: Some("pnpm db:up".into()),
            }),
            packages: Read::Read(vec!["nodejs_22".into(), "pnpm".into(), "postgresql_17".into()]),
        };
        let panel = cx.new(|cx| EnvironmentPanel {
            place: Place {
                seat: Seat::here("/var/lib/koyo/work/monorepo-environment"),
                project: "/var/lib/koyo/projects/monorepo".into(),
                worktree: WorktreeId("environment".into()),
                name: "monorepo".into(),
            },
            environment: save.map(|save| Environment {
                written: Some(written),
                save,
            }),
            agent: Some(Agent {
                thread: ThreadId("setup".into()),
                working: false,
            }),
            saving: false,
            error: None,
            focus: cx.focus_handle(),
        });
        Stage { panel }
    }
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        div()
            .size_full()
            .p(px(6.))
            .bg(p.raised)
            .child(island(p).size_full().child(self.panel.clone()))
    }
}
