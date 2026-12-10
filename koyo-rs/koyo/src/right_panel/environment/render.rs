//! How the Environment panel looks: its header, then, until it has read `.koyo/`, that it reads
//! it, beside a spinner; then what's written, the install and start scripts and the packages,
//! each under its name; then how it stands, a save's checklist (`shell::checklist`), what failed
//! and the output of the step that did, and **Save** or **Send to Agent**; what went wrong last
//! under all of it.

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    Context, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use koyo_workspace_control::{KoyoScripts, Read, Written};

use super::{EnvironmentPanel, Offer, Said};
use crate::right_panel::{close_button, note, panel_bar};
use crate::checklist::{Line, Mark};
use crate::shell::checklist::{self, Scale, checklist};
use crate::shell::solid;
use crate::theme::{self, Palette};

/// How high the output of a step that failed shows at most before it scrolls.
const OUTPUT: f32 = 240.;
/// What it says until it has read what `.koyo/` holds, a spinner turning beside it.
const READING: &str = "Reading .koyo/";

impl Render for EnvironmentPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let body = match self.said() {
            Some(said) => self.stands(said, p, cx).into_any_element(),
            None if self.error.is_none() => {
                let reading = Line::marked(Mark::Working, READING);
                note(p).child(checklist::line(&reading, Scale::Text, p)).into_any_element()
            }
            None => div().into_any_element(),
        };
        let error = (self.error.clone())
            .map(|error| div().px_3().pb_3().text_xs().text_color(p.danger).child(error));
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .child(panel_bar(IconName::Container, "Environment", p).child(close_button(p)))
            .child(body)
            .children(error)
    }
}

impl EnvironmentPanel {
    /// What's written, then how it stands, as `said` says it.
    fn stands(&self, said: Said<'_>, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let steps = (!said.checklist.is_empty()).then(|| checklist(&said.checklist, p));
        let sentence = said.sentence.map(|sentence| div().child(sentence));
        let output = said.output.map(|output| {
            div()
                .id("environment-output")
                .max_h(px(OUTPUT))
                .overflow_y_scroll()
                .p_2()
                .rounded(px(6.))
                .bg(p.raised)
                .font_family(p.mono)
                .text_xs()
                .child(output.to_owned())
        });
        let offer = said.offer.map(|offer| {
            let enabled = offer == Offer::SendToAgent || !self.saving;
            solid("environment-offer", enabled, cx)
                .small()
                .label(offer.label())
                .on_click(cx.listener(move |this, _, _, cx| match offer {
                    Offer::Save => this.save(cx),
                    Offer::SendToAgent => this.send_to_agent(cx),
                }))
        });
        div()
            .id("environment-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .children(said.written.map(|written| self::written(written, p)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(steps)
                    .children(sentence)
                    .children(output)
                    .children(offer.map(|offer| div().flex().child(offer))),
            )
    }
}

/// The install and start scripts and the packages `written` names, each under its name; what
/// couldn't be read, why.
fn written(written: &Written, p: Palette) -> Div {
    let scripts = |pick: fn(&KoyoScripts) -> &Option<String>| match &written.scripts {
        Read::Read(scripts) => {
            (pick(scripts).clone()).map_or_else(|| none(p), |script| code(script, p))
        }
        Read::Unread { why } => unread(why, p),
    };
    let packages = match &written.packages {
        Read::Read(packages) if packages.is_empty() => none(p),
        Read::Read(packages) => code(packages.join(" "), p),
        Read::Unread { why } => unread(why, p),
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(part("Install", scripts(|scripts| &scripts.install), p))
        .child(part("Start", scripts(|scripts| &scripts.start), p))
        .child(part("Packages", packages, p))
}

/// What's written under `name`.
fn part(name: &'static str, shown: Div, p: Palette) -> Div {
    let name = div()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.muted)
        .child(name);
    div().flex().flex_col().gap_1().child(name).child(shown)
}

/// A script or the packages, as written.
fn code(text: impl Into<SharedString>, p: Palette) -> Div {
    div().font_family(p.mono).text_xs().child(text.into())
}

/// What's not written.
fn none(p: Palette) -> Div {
    div().text_xs().text_color(p.muted).child("None")
}

/// Why it couldn't be read.
fn unread(why: &str, p: Palette) -> Div {
    div().text_xs().text_color(p.danger).child(why.to_owned())
}
