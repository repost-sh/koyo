//! How the Environment panel looks: its header, then, until it has read `.koyo/`, that it reads
//! it, beside a spinner; then, while its container is made or its agent works, that first, beside
//! a spinner; what's written, section by section (`shown`), each heading over a card of rows, a
//! name and then, muted, what it is, a hairline between each two, as a settings section's rows,
//! and a script as compact code; or the one line of a project that needs nothing; then how it
//! stands, a save's checklist (`shell::checklist`), how long its step under way has taken beside
//! it, counted a second at a time while the window's seen, and how much of it is done as a bar
//! under it where that's counted; what failed and the output of the step that did; and **Save**,
//! **Send to Agent** or **Merge into main**, the merge said beside a spinner in its place while
//! git merges; then what went wrong last, the last line of how it stands: directly under the
//! button pressed when that's refused, where the person looks, scrolling with it, and alone in
//! the reading's place when `.koyo/` couldn't be read at all. Nothing in it takes a key, so it
//! has no focus of its own: a press on a button of its leaves the keyboard where it was, as on
//! any button, and one on the rest of it takes it to the window, as on anything that takes none
//! (`shell/keys.rs`).

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    Context, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use super::shown::{Row, Section, Shown};
use super::super::ToggleEnvironment;
use super::{EnvironmentPanel, Offer, Said};
use crate::checklist::{Line, Mark};
use crate::cut::Cut;
use crate::shell::checklist::{self, Scale, checklist};
use crate::shell::solid;
use crate::sight::tick_later;
use crate::theme::{self, Palette, header};

/// How high the output of a step that failed shows at most before it scrolls.
const OUTPUT: f32 = 240.;
/// What it says until it has read what `.koyo/` holds, a spinner turning beside it.
const READING: &str = "Reading .koyo/";

impl Render for EnvironmentPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        self.ticking = tick_later(self.saving_now(), window, cx);
        let body = match (self.said(), self.wrong(p)) {
            (Some(said), wrong) => self.stands(said, wrong, p, cx).into_any_element(),
            (None, Some(wrong)) => body().child(wrong).into_any_element(),
            (None, None) => {
                let reading = Line::marked(Mark::Working, READING);
                note(p).child(checklist::line(&reading, Scale::Text, p)).into_any_element()
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(panel_bar(p))
            .child(body)
    }
}

impl EnvironmentPanel {
    /// What went wrong last, as its line.
    fn wrong(&self, p: Palette) -> Option<Div> {
        let error = self.error.clone()?;
        let line = div().debug_selector(|| "environment-error".to_owned());
        Some(line.text_xs().text_color(p.danger).child(error))
    }

    /// The setup under way, what's written, then how it stands, as `said` says it, and `wrong`,
    /// what went wrong last, under what it offers.
    fn stands(
        &self,
        said: Said<'_>,
        wrong: Option<Div>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let working = (said.working.as_deref())
            .map(|working| checklist::line(&Line::marked(Mark::Working, working), Scale::Text, p));
        let steps = (!said.checklist.is_empty()).then(|| checklist(&said.checklist, p));
        let count = said.count.map(|count| checklist::bar(count.share(), Scale::Text, p));
        let sentence = said.sentence.map(|sentence| div().child(sentence));
        let doing = (said.doing)
            .map(|doing| checklist::line(&Line::marked(Mark::Working, doing), Scale::Text, p));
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
            let enabled = offer != Offer::Save || !self.saving;
            solid("environment-offer", enabled, cx)
                .debug_selector(|| "environment-offer".to_owned())
                .small()
                .label(offer.label())
                .on_click(cx.listener(move |this, _, window, cx| match offer {
                    Offer::Save => this.save(window.window_handle(), cx),
                    Offer::SendToAgent => this.send_to_agent(cx),
                    Offer::Merge { .. } => this.merge(cx),
                }))
        });
        body()
            .children(working)
            .children(written(said.written, p))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(steps)
                    .children(count)
                    .children(sentence)
                    .children(doing)
                    .children(output)
                    .children(offer.map(|offer| div().flex().child(offer)))
                    .children(wrong),
            )
    }
}

/// What the panel says under its header, a column that fills it and scrolls.
fn body() -> Stateful<Div> {
    div()
        .id("environment-body")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_3()
        .flex()
        .flex_col()
        .gap_3()
}

/// What's written, as `shown` shows it: each section, or the one line of a project that needs
/// nothing; none before a section is known.
fn written(shown: Shown<'_>, p: Palette) -> Option<Div> {
    let column = div().flex().flex_col().gap_3();
    match shown {
        Shown::Sections(sections) if sections.is_empty() => None,
        Shown::Sections(sections) => {
            Some(column.children(sections.into_iter().map(|each| section(each, p))))
        }
        Shown::Nothing(said) => Some(column.child(div().child(said))),
    }
}

/// A section: its heading over its rows, a script as compact code, the rest on a card, a
/// hairline between each two.
fn section(section: Section<'_>, p: Palette) -> Div {
    let heading = div()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.muted)
        .child(section.heading);
    let rows = section.rows.into_iter().enumerate().map(|(index, each)| {
        let line = (index > 0).then(|| div().mx_3().h(px(1.)).bg(p.hairline));
        div().children(line).child(row(each, p))
    });
    let card = div()
        .rounded(px(8.))
        .border_1()
        .border_color(p.hairline)
        .bg(p.raised)
        .flex()
        .flex_col()
        .children(rows);
    div().flex().flex_col().gap_1().child(heading).child(card)
}

/// A row: a name, then what it is, muted; a script, as written; or why a part couldn't be read.
fn row(row: Row<'_>, p: Palette) -> Div {
    let line = div().px_3().py(px(6.)).text_xs();
    match row {
        Row::Named { name, detail } => line
            .flex()
            .justify_between()
            .gap_3()
            .child(div().flex_none().child(name.to_owned()))
            .children(detail.map(|detail| {
                div().min_w_0().cut().text_color(p.muted).child(detail)
            })),
        Row::Code(script) => line.font_family(p.mono).child(script.to_owned()),
        Row::Unread(why) => line.text_color(p.danger).child(why.to_owned()),
    }
}

/// The panel's header, as over a pane (`theme::header`): its icon and name at its left, then the
/// button that closes it.
fn panel_bar(p: Palette) -> Div {
    let glyph = crate::shell::icon(IconName::Container, header::TITLE_ICON);
    let title = header::title(glyph, div().child("Environment"), p);
    let close = header::button("environment-close", IconName::X, false, p)
        .debug_selector(|| "environment-close".to_owned())
        .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleEnvironment), cx));
    let close = header::tip(close, "Close", Some(Box::new(ToggleEnvironment)));
    header::bar(p).child(title).child(close)
}

/// What the panel says in place of what's written, while it reads it.
fn note(p: Palette) -> Div {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .px_4()
        .text_sm()
        .text_color(p.muted)
}
