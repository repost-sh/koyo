//! What the card is laid out in: the phone's grouped list (`koyo-swift/KoyoKit/Sources/KoyoKit/
//! Info`), in its points, at the size the Mac draws them (`theme::on_mac`), as the left sidebar
//! is. Sections, each a raised card of lines under its title, a rule between two lines from where
//! the upper one's words start; lines that open to more, their chevron turning down; and bars that
//! say how far something has come.

use std::f32::consts::FRAC_PI_2;
use std::sync::{Arc, LazyLock};

use gpui_kit::component::Size;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Div, ElementId, FontFeatures, FontWeight, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, Stateful, Styled, div, px, radians, relative,
};
use koyo_agent::work::Pace;

use crate::chat::spinner::Spinning;
use crate::modal;
use crate::symbol::{Symbol, Weight, symbol};
use crate::theme::{Palette, on_mac};

/// What the cards keep from the sidebar's edges, and how round they are: the circle nearest the
/// corner iOS draws.
const SIDE: f32 = on_mac(16.);
const ROUND: f32 = on_mac(28.);
/// Over the first section, and under the last.
const ENDS: f32 = on_mac(8.);
/// Over what's said of a section under it.
const OVER_FOOT: f32 = on_mac(8.);
/// Between two sections, the lower without a title, and round a title.
const BETWEEN: f32 = on_mac(13.);
const OVER_TITLE: f32 = on_mac(16.);
const UNDER_TITLE: f32 = on_mac(10.);

/// What a line keeps from its card's edges, and over and under it.
pub(super) const PAD: f32 = on_mac(20.);
pub(super) const ROW: f32 = on_mac(14.);
/// Over and under a line that stands under another.
pub(super) const UNDER: f32 = on_mac(6.);
/// The column the marks at the head of a line stand in, and the room after it.
pub(super) const MARK: f32 = on_mac(24.);
pub(super) const GAP: f32 = on_mac(10.);
/// Where the words of a line with a mark start.
pub(super) const WORDS: f32 = PAD + MARK + GAP;
/// How big the mark of a line is: one that says a fact, and one beside two lines of words.
const FACT: f32 = on_mac(15.);
pub(super) const THING: f32 = on_mac(17.);

/// The least room words keep beside what goes with them: a long word's.
const WORD: f32 = on_mac(90.);

/// How thick a rule is, and a bar.
const RULE: f32 = 0.5;
const BAR: f32 = on_mac(4.);
/// How big a spinner is.
const SPINNER: f32 = on_mac(13.);
/// How tall a line of body's words is, which a mark, a chevron and a spinner beside them sit in the
/// middle of.
const LINE: f32 = on_mac(22.);
/// What a gauge keeps over and under it, past what every line does.
const GAUGE: f32 = on_mac(4.);

/// Words in iOS's text sizes, by their names there, at the Mac's size of them.
pub(super) fn body(words: Div) -> Div {
    words.text_size(px(on_mac(17.))).line_height(px(LINE))
}

pub(super) fn subheadline(words: Div) -> Div {
    words.text_size(px(on_mac(15.))).line_height(px(on_mac(20.)))
}

pub(super) fn footnote(words: Div) -> Div {
    words.text_size(px(on_mac(13.))).line_height(px(on_mac(18.)))
}

/// Words whose digits are all as wide, so counts and times don't shift as they change.
pub(super) fn tabular(words: Div) -> Div {
    static TABULAR: LazyLock<FontFeatures> =
        LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)])));
    words.font_features(TABULAR.clone())
}

/// A line of a section, and where the rule under it starts, if it has one.
pub(super) struct Line {
    shows: AnyElement,
    rule: Option<f32>,
}

impl Line {
    /// A line whose words start `words` from its card's edge.
    pub(super) fn new(shows: impl IntoElement, words: f32) -> Self {
        Line { shows: shows.into_any_element(), rule: Some(words) }
    }

    /// With no rule under it, as what's under it is part of it.
    pub(super) fn joined(mut self) -> Self {
        self.rule = None;
        self
    }
}

/// A card of lines, its title over it and what's said of it under it.
pub(super) struct Section {
    title: Option<AnyElement>,
    lines: Vec<Line>,
    foot: Option<Div>,
}

impl Section {
    /// The section of `lines`, which isn't shown without any.
    pub(super) fn new(lines: Vec<Line>) -> Self {
        Section { title: None, lines, foot: None }
    }

    pub(super) fn titled(mut self, title: impl IntoElement) -> Self {
        self.title = Some(title.into_any_element());
        self
    }

    pub(super) fn foot(mut self, foot: Option<Div>) -> Self {
        self.foot = foot;
        self
    }

    fn draw(self, first: bool, p: Palette) -> Div {
        let last = self.lines.len().saturating_sub(1);
        let lines = self.lines.into_iter().enumerate().map(|(at, line)| {
            let rule = line.rule.filter(|_| at < last);
            div().relative().child(line.shows).children(rule.map(|words| {
                div()
                    .absolute()
                    .bottom_0()
                    .left(px(words))
                    .right(px(PAD))
                    .h(px(RULE))
                    .bg(p.separator)
            }))
        });
        div()
            .flex()
            .flex_col()
            .when(self.title.is_none() && !first, |section| section.pt(px(BETWEEN)))
            .children(self.title)
            .child(
                div()
                    .debug_selector(|| "chat-details-section".into())
                    .flex()
                    .flex_col()
                    .rounded(px(ROUND))
                    .overflow_hidden()
                    .bg(p.rows)
                    .children(lines),
            )
            .children(self.foot.map(|foot| footnote(foot).px(px(PAD)).pt(px(OVER_FOOT))))
    }
}

/// The sections with any lines, one under another, as tall as what they show.
pub(super) fn list(sections: impl IntoIterator<Item = Section>, p: Palette) -> Div {
    let shown = sections.into_iter().filter(|section| !section.lines.is_empty()).enumerate();
    div()
        .flex()
        .flex_col()
        .px(px(SIDE))
        .py(px(ENDS))
        .text_color(p.text)
        .children(shown.map(|(at, section)| section.draw(at == 0, p)))
}

/// A section's title.
pub(super) fn title(says: &'static str) -> Div {
    body(div())
        .flex()
        .items_center()
        .justify_between()
        .px(px(PAD))
        .pt(px(OVER_TITLE))
        .pb(px(UNDER_TITLE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(says)
}

/// A line with room over and under it, as yet with nothing on it.
pub(super) fn line() -> Div {
    body(div()).flex().items_start().gap(px(GAP)).px(px(PAD)).py(px(ROW))
}

/// The column at the head of a line, `mark` in its middle.
pub(super) fn marked(mark: impl IntoElement) -> Div {
    div()
        .flex_shrink_0()
        .w(px(MARK))
        .flex()
        .justify_center()
        .child(on_first_line(mark))
}

/// `shows` in the middle of a line's first line of words.
fn on_first_line(shows: impl IntoElement) -> Div {
    div().flex_shrink_0().h(px(LINE)).flex().items_center().child(shows)
}

/// A line that says a fact: what marks it, and what it says, whole, wrapping onto the lines it
/// takes.
pub(super) fn fact(mark: &'static str, says: impl Into<SharedString>, p: Palette) -> Div {
    fact_beside(mark, says, None, p)
}

/// A line that says a fact, and what goes with it at its far side, level with its first line of
/// words.
pub(super) fn fact_beside(
    mark: &'static str,
    says: impl Into<SharedString>,
    beside: impl Into<Option<Div>>,
    p: Palette,
) -> Div {
    line()
        .child(marked(symbol(mark, FACT).text_color(p.muted)))
        .child(level(div().child(says.into()), beside))
}

/// `says`, wrapping onto the lines it takes, and what goes with it at its far side, on its first
/// line; or under it, where the two have no room for a word beside each other.
pub(super) fn level(says: Div, beside: impl Into<Option<Div>>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(px(GAP))
        .child(says.flex_1().min_w(px(WORD)))
        .children(beside.into().map(Styled::ml_auto))
}

/// A line that says what a thing is and, under that, how it is, `mark` beside the two.
pub(super) fn thing(mark: impl IntoElement, says: impl Into<SharedString>, how: Option<Div>) -> Div {
    line().items_center().child(marked(mark)).child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(div().line_height(px(on_mac(20.))).child(says.into()))
            .children(how.map(footnote)),
    )
}

/// What's at a line's far side, kept whole.
pub(super) fn aside(says: impl Into<SharedString>, color: Hsla) -> Div {
    tabular(div()).flex_shrink_0().text_color(color).child(says.into())
}

/// `row`, which does something on a click, lit under the pointer as what's chosen is: a card in a
/// light theme is as much lighter than what it's on as `hover` is darker, and would be lost in it.
pub(super) fn clickable(row: Div, id: impl Into<ElementId>, p: Palette) -> Stateful<Div> {
    row.id(id).cursor_pointer().hover(move |row| row.bg(p.selected))
}

/// The chevron of a line that goes somewhere.
pub(super) fn onward(p: Palette) -> Symbol {
    symbol("chevron.right", on_mac(11.)).weight(Weight::Semibold).text_color(p.muted)
}

/// The chevron of a line that opens to more, turned down while it's open.
pub(super) fn folding(open: bool, p: Palette) -> Div {
    let turned = radians(if open { FRAC_PI_2 } else { 0. });
    let chevron = symbol("chevron.right", on_mac(13.)).weight(Weight::Semibold).rotate(turned);
    on_first_line(chevron.text_color(p.text.opacity(0.4)))
}

/// A bar `share` full of `fill`.
fn bar(share: f32, fill: Hsla, p: Palette) -> Div {
    let filled = div().h_full().rounded_full().bg(fill).w(relative(share));
    div().h(px(BAR)).w_full().rounded_full().bg(p.track).child(filled)
}

/// How far along something is: `leading`, and what's said of it at the far side, `gap` over a bar
/// `share` full of `fill`.
pub(super) fn gauge(
    leading: Div,
    says: String,
    gap: f32,
    (share, fill): (f32, Hsla),
    p: Palette,
) -> Div {
    let words = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .justify_between()
        .gap_x(px(GAP))
        .child(leading)
        .child(subheadline(aside(says, p.muted)));
    body(div())
        .flex()
        .flex_col()
        .gap(px(gap))
        .px(px(PAD))
        .py(px(ROW + GAUGE))
        .child(words)
        .child(bar(share, fill, p))
}

/// The spinner of an agent at work.
pub(super) fn working() -> Spinning {
    Spinning::new("working", (SPINNER, Pace::Agent))
}

/// The wheel of something being done, at a line's far side.
pub(super) fn busy(p: Palette) -> Div {
    on_first_line(modal::wheel(Size::Small, p.muted))
}
