//! The card's orchestrator: which of its planner and its executor works, or the two models while
//! it's at rest, and the plan they go by, which opens in the artifact overlay on a click.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClickEvent, Context, Div, ParentElement as _, StatefulInteractiveElement as _, Styled as _, div,
};
use koyo_agent::replica::Replica;
use koyo_agent::swarm::{Orchestrator, OrchestratorPhase};
use koyo_agent::words::{orchestrator_handoffs, orchestrator_models, orchestrator_phase};

use super::super::ChatView;
use super::list::{
    self, Line, Section, THING, WORDS, aside, clickable, footnote, onward, thing,
};
use crate::symbol::symbol;
use crate::theme::Palette;

pub(super) fn section(
    replica: Option<&Replica>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Section> {
    let replica = replica?;
    let orch = replica.thread.orchestrator.as_ref()?;
    let mut lines = vec![Line::new(standing(orch, replica.work().any(), p), WORDS)];
    if let Some(path) = orch.plan_path.clone() {
        let mark = symbol("doc.text.fill", THING).text_color(p.muted);
        let handoffs = footnote(aside(orchestrator_handoffs(orch.handoffs), p.muted));
        let plan = thing(mark, "Execution Plan", None).child(handoffs).child(onward(p));
        let plan = clickable(plan, "chat-details-orchestrator-plan", p).on_click(cx.listener(
            move |view, _: &ClickEvent, window, cx| view.open_artifact(path.clone(), window, cx),
        ));
        lines.push(Line::new(plan, WORDS));
    }
    Some(Section::new(lines).titled(list::title("Orchestrator")))
}

/// Which of the two works now and on what model, or that neither does and the models they're on.
fn standing(orch: &Orchestrator, working: bool, p: Palette) -> Div {
    let (says, color) = match orch.phase {
        _ if !working => ("Orchestrator", p.muted),
        OrchestratorPhase::Planning => (orchestrator_phase(orch.phase), p.waiting),
        OrchestratorPhase::Executing => (orchestrator_phase(orch.phase), p.working),
    };
    let active = orch.active_model.clone().filter(|model| working && !model.is_empty());
    let models = active.unwrap_or_else(|| orchestrator_models(orch));
    let how = (!models.is_empty()).then(|| div().text_color(p.muted).child(models));
    let mark = symbol("point.3.connected.trianglepath.dotted", THING).text_color(color);
    thing(mark, says, how)
        .when(working, |line| line.child(list::working()))
}
