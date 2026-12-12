//! What the Environment panel's offer is refused for (CL-I-06, D-42): **Save** refused in git's
//! words, and **Merge into main** refused over a checkout of `main` with changes not committed,
//! each say why in a line drawn directly under the button pressed, where the person looks.

use gpui_kit::{Pixels, TestAppContext, px};
use koyo_workspace_control::{ContainerState, Environment, Save};

use super::merge::{answer, saved};
use super::{Offer, Rig, started, until, written};
use crate::modal;
use crate::test_support::{click, drawn, git, write};

/// How far under what the panel offers a line of how it stands is drawn.
const UNDER: Pixels = px(8.);

#[gpui_kit::test]
fn a_refused_save_and_a_refused_merge_each_say_why_directly_under_the_button_pressed(
    cx: &mut TestAppContext,
) {
    let rig = started("set-up-environment-refused", false, cx);
    write(&rig.here, "server.js", b"listen();\n");
    git(&rig.here, &["add", "server.js"]);
    git(&rig.here, &["commit", "--quiet", "-m", "Serve"]);
    rig.container(ContainerState::Running);
    rig.tell(Environment {
        written: written(),
        save: Save::Unsaved,
    });
    let offer = |cx: &TestAppContext| rig.said(cx).and_then(|said| said.4);
    until(cx, "Save", |cx| offer(cx) == Some(Offer::Save));
    let panel = rig.panel(cx).unwrap();
    let error = |cx: &TestAppContext| panel.read_with(cx, |panel, _| panel.error().map(str::to_owned));

    git(&rig.here, &["config", "user.name", ""]);
    click(rig.window, "environment-offer", cx);
    let unknown = "Couldn't save the environment: Author identity unknown\n";
    until(cx, "Save refused", |cx| error(cx).is_some_and(|said| said.starts_with(unknown)));
    let save = from_the_offer(&rig, cx);

    git(&rig.here, &["config", "user.name", "Ana Lima"]);
    git(&rig.here, &["config", "user.email", "ana@example.com"]);
    saved(&rig, "install: pnpm install\n", cx);
    until(cx, "asked to merge", |cx| cx.read(modal::window).is_some());
    answer("button-confirm-cancel", cx);
    let into = Offer::Merge {
        into: "main".to_owned(),
    };
    until(cx, "Merge into main", |cx| offer(cx) == Some(into.clone()));
    assert_eq!(error(cx), None, "Save pressed again takes its refusal away");

    write(&rig.here, "server.js", b"listen(); // x\n");
    let was = rig.tip("main");
    click(rig.window, "environment-offer", cx);
    let dirty = format!("Couldn't merge into main: {} has changes not committed.", rig.here.display());
    until(cx, "Merge into main refused", |cx| error(cx) == Some(dirty.clone()));
    assert_eq!(rig.tip("main"), was, "nothing merged");
    let merge = from_the_offer(&rig, cx);

    let stood = [("Save refused", save), ("Merge into main refused", merge)];
    let away: Vec<_> = stood.iter().filter(|(_, from)| *from != (UNDER, px(0.))).collect();
    assert!(away.is_empty(), "said away from the button pressed, (under it, right of it): {away:?}");
}

/// Where the panel's line of what went wrong last is drawn from the button it offers: how far
/// under its foot, and how far right of its left edge.
fn from_the_offer(rig: &Rig, cx: &mut TestAppContext) -> (Pixels, Pixels) {
    let offer = drawn(rig.window, "environment-offer", cx).expect("what the panel offers");
    let line = drawn(rig.window, "environment-error", cx).expect("what went wrong last");
    (line.top() - offer.bottom(), line.left() - offer.left())
}
