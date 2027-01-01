//! The card's artifacts: the structured Markdown its agent wrote, each opening the artifact
//! overlay on a click. The plan an orchestrator keeps is with the orchestrator instead.

use gpui_kit::{
    ClickEvent, Context, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, div,
};
use koyo_agent::replica::Replica;
use koyo_agent::swarm::Artifact;

use super::super::ChatView;
use super::list::{self, Line, Section, THING, WORDS, clickable, onward, thing};
use crate::symbol::symbol;
use crate::theme::Palette;

pub(super) fn section(
    replica: Option<&Replica>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Section> {
    let thread = &replica?.thread;
    let plan = thread.orchestrator.as_ref().and_then(|orch| orch.plan_path.as_deref());
    let artifacts = thread.artifacts.iter().filter(|artifact| plan != Some(artifact.path.as_str()));
    let lines = artifacts.enumerate().map(|(at, artifact)| line(at, artifact, p, cx));
    Some(Section::new(lines.collect()).titled(list::title("Artifacts")))
}

fn line(at: usize, artifact: &Artifact, p: Palette, cx: &Context<ChatView>) -> Line {
    let color = if artifact.request_feedback { p.waiting } else { p.muted };
    let mark = symbol("doc.text.fill", THING).text_color(color);
    let summary = artifact.summary.clone().filter(|summary| !summary.is_empty());
    let how = match summary {
        Some(summary) => {
            Some(div().line_clamp(2).text_color(p.muted).child(summary))
        }
        None if artifact.request_feedback => {
            Some(div().text_color(p.waiting).child("Needs review"))
        }
        None => None,
    };
    let path = artifact.path.clone();
    let shows = thing(mark, artifact.title.clone(), how).child(onward(p));
    let shows = clickable(shows, SharedString::from(format!("chat-details-artifact-{at}")), p)
        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
            view.open_artifact(path.clone(), window, cx);
        }));
    Line::new(shows, WORDS)
}
