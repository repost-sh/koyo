//! The chat details card's Orchestrator section: shows the active planner/executor phase while
//! running, the paired models while idle, and a row opening the rendered execution plan overlay.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClickEvent, Context, Div, ParentElement as _, StatefulInteractiveElement as _, Styled as _, div,
    px,
};
use koyo_agent::replica::Replica;
use koyo_agent::swarm::OrchestratorPhase;
use koyo_agent::words::{orchestrator_handoffs, orchestrator_models, orchestrator_phase};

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
    let orch = replica.thread.orchestrator.as_ref()?;
    let working = replica.work().any();
    let (label, detail, color) = if working {
        let tint = match orch.phase {
            OrchestratorPhase::Planning => p.waiting,
            OrchestratorPhase::Executing => p.added,
        };
        let detail = orch
            .active_model
            .clone()
            .unwrap_or_else(|| orchestrator_models(orch));
        (orchestrator_phase(orch.phase), detail, tint)
    } else {
        ("Orchestrator", orchestrator_models(orch), p.muted)
    };
    let status_row = row(IconName::Bot, p).py(px(4.)).child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(cut_to_fit(label).text_color(p.text))
            .when(!detail.is_empty(), |col| {
                col.child(cut_to_fit(detail).text_xs().text_color(color))
            }),
    );
    let mut column = div().flex().flex_col().child(status_row);
    if let Some(path) = orch.plan_path.as_ref() {
        let path = path.clone();
        let plan_row = row(IconName::FileText, p)
            .child(div().flex_1().min_w_0().child("Execution plan"))
            .child(meta(orchestrator_handoffs(orch.handoffs), p.muted));
        column = column.child(
            clickable(plan_row, "chat-details-orchestrator-plan", p).on_click(cx.listener(
                move |view, _: &ClickEvent, window, cx| {
                    view.open_artifact(path.clone(), window, cx);
                },
            )),
        );
    }
    Some(column)
}
