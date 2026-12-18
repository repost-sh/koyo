//! Cloud's progress as the app draws it (`docs/cloud.md` 6.1, 6.3): a worktree's row in the
//! sidebar while its container is made, the step under way turning beside it; and the Environment
//! panel at its width, reading `.koyo/` beside a spinner; its agent at work, beside a spinner,
//! over what's known of the project before the agent wrote anything, its dependencies and
//! services, then with its flake written too; what's written, section by section, with **Save**;
//! a project that needs nothing, in one line; parts that couldn't be read, each saying why; a
//! save under way, the steps it took checked and the one it's at turning, a line each, how long
//! it's taken and what's left under it, and, starting its services, how much Compose has pulled
//! as a bar under that; then one that failed, an X on the step that failed, what failed and its
//! output under it, with **Send to Agent**; saved, with **Merge into main**; and merged into main,
//! its push the person's. Saved as PNGs in `.artifacts/qa/environment/`:
//!
//! ```sh
//! Q=$PWD/.artifacts/qa/environment && mkdir -p $Q/tmp &&
//!   KOYO_CONFIG_DIR=$Q/config KOYO_DATA_DIR=$Q/data KOYO_LOG_DIR=$Q/logs TMPDIR=$Q/tmp \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-environment
//! ```

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    VisualTestAppContext, Window, div, px, size,
};
use koyo_agent::ids::ThreadId;
use koyo_workspace_control::{
    ComposeService, ContainerState, ContainerStep, Count, Dependency, Environment, KoyoYml, Nix,
    Package, Pace, Part, ProjectPart, Save, SaveFailure, SaveStep, WorktreeId, Written,
};

use super::{Agent, EnvironmentPanel, Merge, Place, Setup};
use crate::place::Seat;
use crate::theme::{self, ENVIRONMENT_WIDTH, card::island};
use crate::visual::{Drawn, Result, out_dir};

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/environment";
/// The bytes Compose has pulled of all it will, as its services start.
const PULLED: Count = Count { done: 1_279_187, of: 1_785_759 };
/// How high the panel is drawn.
const HEIGHT: f32 = 900.;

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

/// This checkout's row in the sidebar while its container is made, at its services, Compose
/// counting what it pulls, how long it's taken and what's left under it.
fn making() -> Result<PathBuf> {
    let mut drawn = Drawn::open_on_checkout(OUT, &[])?;
    let shell = drawn.shell.clone();
    drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                if let Some(unit) = shared.workspace.branch_mut(by) {
                    unit.container = Some(ContainerState::Working {
                        step: ContainerStep::Services,
                        pace: paced(Some(PULLED)),
                    });
                }
                cx.notify();
            });
        });
    });
    drawn.save("worktree-making.png")
}

/// The panel reading `.koyo/`; its agent at work, nothing written yet, then its flake written;
/// what's written, filled; a project that needs nothing; parts unread; saving, at its services,
/// its environment built, tried in a fresh container and installed; then failed at install, after
/// its environment and container.
fn panel() -> Result<Vec<PathBuf>> {
    let out = out_dir(OUT)?;
    let platform = gpui_kit::platform::current_platform(false);
    let mut cx =
        VisualTestAppContext::with_asset_source(platform, Arc::new(gpui_kit::assets::AllAssets));
    cx.update(crate::test_support::init);
    let made = vec![SaveStep::Environment, SaveStep::Container];
    let saving = Save::Saving {
        done: [made.as_slice(), &[SaveStep::Install]].concat(),
        step: SaveStep::Services,
        pace: paced(Some(PULLED)),
    };
    let building = Save::Saving {
        done: Vec::new(),
        step: SaveStep::Environment,
        pace: paced(None),
    };
    let failed = Save::Failed {
        done: made,
        step: SaveStep::Install,
        failure: SaveFailure::Project {
            part: ProjectPart::Install,
            detail: "install exited with 1".to_owned(),
            output: "ERR_PNPM_NO_LOCKFILE  Cannot install with \"frozen-lockfile\" because \
                     pnpm-lock.yaml is absent"
                .to_owned(),
        },
    };
    let mut saved = Vec::new();
    let environment = |written, save| Some(Environment { written, save });
    let nix = Written {
        nix: filled().nix,
        ..own()
    };
    let into = |merged| Merge {
        into: Some("main".to_owned()),
        merging: false,
        merged,
    };
    let none = Merge::default;
    let states = [
        (None, false, none(), "environment-reading.png"),
        (environment(own(), Save::Unsaved), true, none(), "environment-working.png"),
        (environment(nix, Save::Unsaved), true, none(), "environment-working-nix.png"),
        (environment(filled(), Save::Unsaved), false, none(), "environment-filled.png"),
        (environment(nothing(), Save::Unsaved), false, none(), "environment-nothing.png"),
        (environment(unread(), Save::Unsaved), false, none(), "environment-unread.png"),
        (environment(filled(), building), false, none(), "environment-building.png"),
        (environment(filled(), saving), false, none(), "environment-saving.png"),
        (environment(filled(), failed), false, none(), "environment-failed.png"),
        (environment(filled(), Save::Saved), false, into(false), "environment-saved.png"),
        (environment(filled(), Save::Saved), false, into(true), "environment-merged.png"),
    ];
    for (environment, working, merge, name) in states {
        let window = cx
            .open_offscreen_window(size(px(ENVIRONMENT_WIDTH), px(HEIGHT)), |window, cx| {
                let stage = cx.new(|cx| Stage::new(environment, (working, merge), cx));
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

/// A step under way for 1m 42s of the 3 minutes it took the last times, 2m 30s of steps after
/// it, `count` of it done as Compose counts it.
fn paced(count: Option<Count>) -> Pace {
    Pace {
        since: Pace::now() - 102,
        count,
        takes: Some(180),
        after: Some(150),
    }
}

/// What's written of a project of Node and Postgres: Nix's packages, pnpm's lockfile, its
/// database and cache from its compose file, and its install.
fn filled() -> Written {
    let package = |name: &str, version: &str| Package {
        name: name.into(),
        version: Some(version.into()),
    };
    let service = |name: &str, image: &str, port: &str| ComposeService {
        name: name.into(),
        image: Some(image.into()),
        ports: vec![port.into()],
    };
    Written {
        tree: Some("4b825dc6".into()),
        nix: Nix {
            nixpkgs: Part::Read("nixos-26.11".into()),
            packages: Part::Read(vec![package("nodejs", "22.11.0"), package("pnpm", "9.15.0")]),
        },
        dependencies: Part::Read(vec![Dependency {
            manager: "pnpm".into(),
            lockfile: "pnpm-lock.yaml".into(),
        }]),
        services: Part::Read(vec![
            service("db", "postgres:16", "5432"),
            service("redis", "redis:7", "6379"),
        ]),
        yml: Part::Read(KoyoYml {
            install: Some("pnpm install --frozen-lockfile".into()),
            start: Some("pnpm db:migrate".into()),
            processes: BTreeMap::from([
                ("web".into(), "pnpm --filter web dev".into()),
                ("worker".into(), "pnpm --filter worker start".into()),
            ]),
        }),
    }
}

/// What's known of that project before its agent wrote anything: its lockfile, and the services
/// of its own compose file.
fn own() -> Written {
    let filled = filled();
    Written {
        dependencies: filled.dependencies,
        services: filled.services,
        ..Written::default()
    }
}

/// What's written of a project that needs nothing installed or started.
fn nothing() -> Written {
    Written {
        tree: Some("4b825dc6".into()),
        nix: Nix {
            nixpkgs: Part::Read("nixos-26.11".into()),
            packages: Part::Read(Vec::new()),
        },
        dependencies: Part::Read(Vec::new()),
        services: Part::Read(Vec::new()),
        yml: Part::Read(KoyoYml {
            install: None,
            start: None,
            processes: BTreeMap::new(),
        }),
    }
}

/// What's written where nix couldn't evaluate the flake and Compose couldn't read its file.
fn unread() -> Written {
    let mut written = filled();
    written.nix.packages = Part::Unread {
        why: "nix exited with 1: error: attribute 'nodejs_99' missing".into(),
    };
    written.services = Part::Unread {
        why: "docker exited with 1: open /var/lib/koyo/work/monorepo/compose.yml: no such file \
              or directory"
            .into(),
    };
    written
}

/// The panel on an island as the right panel holds it, of monorepo's environment set up on
/// `koyo/environment`, as `environment` says, its container made and its agent at work when
/// `working`, done otherwise, its merge into main as `merge` says; or, with none, before it has
/// read `.koyo/`.
struct Stage {
    panel: Entity<EnvironmentPanel>,
}

impl Stage {
    fn new(
        environment: Option<Environment>,
        (working, merge): (bool, Merge),
        cx: &mut Context<Self>,
    ) -> Stage {
        let panel = cx.new(|_| EnvironmentPanel {
            place: Place {
                seat: Seat::here("/var/lib/koyo/work/monorepo-environment"),
                project: "/var/lib/koyo/projects/monorepo".into(),
                worktree: WorktreeId("environment".into()),
                name: "monorepo".into(),
                here: Some("/Users/me/monorepo".into()),
            },
            environment,
            setup: Setup {
                making: false,
                agent: Some(Agent {
                    thread: ThreadId("setup".into()),
                    working,
                }),
            },
            saving: false,
            ask_over: None,
            merge,
            error: None,
            ticking: None,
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
