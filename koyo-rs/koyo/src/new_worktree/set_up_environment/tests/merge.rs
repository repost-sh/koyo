//! A saved environment merged into the project's default branch on this Mac: once a save **Save**
//! was pressed for ends saved, Koyo asks, once, whether to merge it into `main`; **Not now**
//! leaves **Merge into main** in the panel, which merges it; and the next save's question merges
//! it with **Merge**.

use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use koyo_workspace_control::{ContainerState, Environment, Pace, Request, Save, SaveStep};

use super::{Offer, Rig, started, until, written};
use crate::modal;
use crate::right_panel::environment::EnvironmentPanel;
use crate::test_support::{center_of, draw, git};

/// What Koyo asks once a save ends saved.
const ASKED: [&str; 4] = [
    "Merge the environment into main?",
    "It merges koyo/environment into main on this Mac. Pushing main stays yours.",
    "Not now",
    "Merge",
];
const MERGED: &str = "Merged into main. Push main to use it on your other devices.";

#[gpui_kit::test]
fn once_saved_koyo_asks_once_to_merge_into_main_and_merges_it_as_the_person_says(
    cx: &mut TestAppContext,
) {
    let rig = started("set-up-environment-merge", false, cx);
    let followed = Request::FollowEnvironment {
        project: rig.project.clone(),
        worktree: rig.id.clone(),
    };
    until(cx, "the panel follows it", |_| rig.there.asked().contains(&followed));
    rig.container(ContainerState::Running);
    rig.tell(Environment {
        written: written(),
        save: Save::Unsaved,
    });
    let offer = |cx: &TestAppContext| rig.said(cx).and_then(|said| said.4);
    until(cx, "Save", |cx| offer(cx) == Some(Offer::Save));
    git(&rig.here, &["config", "user.name", "Ana Lima"]);
    git(&rig.here, &["config", "user.email", "ana@example.com"]);

    saved(&rig, "install: pnpm install\n", cx);
    let asked = ASKED.map(str::to_owned).to_vec();
    until(cx, "asked to merge", |cx| cx.read(modal::asked) == Some(asked.clone()));
    answer("button-confirm-cancel", cx);
    until(cx, "Not now", |cx| cx.read(modal::window).is_none());
    let into = Offer::Merge {
        into: "main".to_owned(),
    };
    until(cx, "Merge into main", |cx| offer(cx) == Some(into.clone()));
    assert_ne!(rig.tip("main"), rig.tip("koyo/environment"), "nothing merged yet");
    rig.tell(Environment {
        written: written(),
        save: Save::Saved,
    });
    cx.run_until_parked();
    assert!(cx.read(modal::window).is_none(), "asked once a save");

    let panel = rig.panel(cx).unwrap();
    panel.update(cx, EnvironmentPanel::merge);
    let sentence = |cx: &TestAppContext| rig.said(cx).and_then(|said| said.1);
    until(cx, "merged", |cx| sentence(cx).as_deref() == Some(MERGED));
    assert_eq!(rig.tip("main"), rig.tip("koyo/environment"));
    assert!(rig.here.join(".koyo/koyo.yml").exists(), "main has it checked out");

    saved(&rig, "install: pnpm install --frozen-lockfile\n", cx);
    until(cx, "asked again for the next save", |cx| cx.read(modal::asked) == Some(asked.clone()));
    answer("button-confirm-yes", cx);
    until(cx, "merged again", |cx| sentence(cx).as_deref() == Some(MERGED));
    assert_eq!(rig.tip("main"), rig.tip("koyo/environment"));
    let yml = std::fs::read_to_string(rig.here.join(".koyo/koyo.yml")).unwrap();
    assert_eq!(yml, "install: pnpm install --frozen-lockfile\n");
}

/// Clicks the question's button `button`, which closes it.
pub(super) fn answer(button: &str, cx: &mut TestAppContext) {
    let over = cx.read(modal::window).unwrap();
    draw(over, cx);
    let at = center_of(over, button, cx);
    VisualTestContext::from_window(over, cx).simulate_click(at, Modifiers::default());
}

/// **Save** pressed in `rig`'s window, the server asked, its branch taken by this Mac with
/// `.koyo/koyo.yml` saying `yml`, then the save under way and saved, as the server tells.
pub(super) fn saved(rig: &Rig, yml: &str, cx: &mut TestAppContext) {
    let panel = rig.panel(cx).unwrap();
    let asked_before = rig.there.asked().len();
    panel.update(cx, |panel, cx| panel.save(rig.window, cx));
    let save = |request: &Request| matches!(request, Request::SaveEnvironment { .. });
    until(cx, "the server asked to save", |_| {
        rig.there.asked().iter().skip(asked_before).any(save)
    });
    let base = if rig.tip("koyo/environment").is_empty() { "main" } else { "koyo/environment" };
    git(&rig.here, &["switch", "--quiet", "-C", "koyo/environment", base]);
    std::fs::create_dir_all(rig.here.join(".koyo")).unwrap();
    std::fs::write(rig.here.join(".koyo/koyo.yml"), yml).unwrap();
    git(&rig.here, &["add", ".koyo"]);
    git(&rig.here, &["commit", "--quiet", "-m", "Add Koyo environment"]);
    git(&rig.here, &["switch", "--quiet", "main"]);
    rig.tell(Environment {
        written: written(),
        save: Save::Saving {
            done: Vec::new(),
            step: SaveStep::Branch,
            pace: Pace {
                since: Pace::now() + 60,
                count: None,
                takes: None,
                after: None,
            },
        },
    });
    rig.tell(Environment {
        written: written(),
        save: Save::Saved,
    });
}
