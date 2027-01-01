//! The chat details card's Artifacts section: lists structured Markdown artifacts written by the
//! agent, opening the Artifact preview/review overlay on click.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClickEvent, Context, Div, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, div,
};
use koyo_agent::replica::Replica;

use super::super::ChatView;
use super::{clickable, meta, row};
use crate::shell::cut_to_fit;
use crate::theme::Palette;

pub(super) fn section(
    replica: Option<&Replica>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Div> {
    let replica = replica?;
    let plan_path = replica
        .thread
        .orchestrator
        .as_ref()
        .and_then(|orch| orch.plan_path.as_deref());
    let artifacts: Vec<_> = replica
        .thread
        .artifacts
        .iter()
        .filter(|artifact| plan_path != Some(artifact.path.as_str()))
        .collect();
    if artifacts.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_col()
            .children(artifacts.iter().enumerate().map(|(at, artifact)| {
                let path = artifact.path.clone();
                let line = row(IconName::FileText, p)
                    .child(cut_to_fit(artifact.title.clone()).flex_1().min_w_0())
                    .when(artifact.request_feedback, |line| {
                        line.child(meta("Review", p.waiting))
                    });
                clickable(line, SharedString::from(format!("chat-details-artifact-{at}")), p)
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        view.open_artifact(path.clone(), window, cx);
                    }))
            })),
    )
}
