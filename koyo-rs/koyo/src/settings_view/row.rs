//! A row of a settings page: one setting, or a thing with settings of its own folded under it.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement, RenderOnce, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};

use crate::checklist::Line;
use crate::cut::Cut;
use crate::shell::checklist::{self, Scale};
use crate::shell::icon;
use crate::theme::{self, Palette};

/// How wide the room for a row's mark is, and the gap between it and the row's name.
const MARK: f32 = 28.;
const MARK_GAP: f32 = 12.;

/// One setting: its name and what it does on the left, the controls that change it on the
/// right. One that stands for a thing with settings of its own, as an agent does, has its
/// mark before its name, a word beside it, a line of code under it, and its details folded
/// under it, opened by the chevron at its right. One that says how something stands, as a device
/// connected, updating or ready for Cloud, says it as a line of a checklist: a spinner beside work
/// under way, a check once it's done, an X where it failed, and room for a mark where there's
/// none, so its words keep their place as its mark changes. One that does something when it's
/// clicked, as an account's that makes it the one in use, does it on a click on its mark and
/// words; its controls do what they do.
#[derive(IntoElement)]
pub struct SettingRow {
    title: SharedString,
    said: Option<Said>,
    controls: Vec<AnyElement>,
    disabled: bool,
    mark: Option<AnyElement>,
    badge: Option<SharedString>,
    code: Option<SharedString>,
    details: Option<(SharedString, Vec<AnyElement>)>,
    clicked: Option<(ElementId, Clicked)>,
}

/// What a click on a row does.
type Clicked = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

impl SettingRow {
    pub fn new(title: impl Into<SharedString>) -> Self {
        SettingRow {
            title: title.into(),
            said: None,
            controls: Vec::new(),
            disabled: false,
            mark: None,
            badge: None,
            code: None,
            details: None,
            clicked: None,
        }
    }

    /// What it does, under its name.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.said = Some(Said::Does(description.into()));
        self
    }

    /// How what it stands for stands, under its name, as `line` marks it.
    pub fn stands(mut self, line: Line) -> Self {
        self.said = Some(Said::Stands(line));
        self
    }

    /// `line` under its name: beside its mark while it has one, as `stands` draws it, as while
    /// what it says is under way, and as what the row does once it has none.
    pub fn says(self, line: Line) -> Self {
        match line.mark {
            Some(_) => self.stands(line),
            None => self.description(line.words),
        }
    }

    /// What it says, as a test or a visual check reads it: its name, and under it its badge, its
    /// words and its code.
    #[cfg(any(test, feature = "visual-check"))]
    pub fn words(&self) -> String {
        let said = self.said.as_ref().map(Said::words);
        let under = [self.badge.as_deref(), said, self.code.as_deref()];
        let under: Vec<&str> = under.into_iter().flatten().collect();
        if under.is_empty() {
            self.title.to_string()
        } else {
            format!("{}: {}", self.title, under.join(" · "))
        }
    }

    /// Its name.
    #[cfg(test)]
    pub(super) fn title(&self) -> &str {
        &self.title
    }

    /// The mark beside what it says of how something stands; none beside what it does.
    #[cfg(test)]
    pub(super) fn stands_marked(&self) -> Option<crate::checklist::Mark> {
        match &self.said {
            Some(Said::Stands(line)) => line.mark,
            Some(Said::Does(_)) | None => None,
        }
    }

    /// Whether its name, what it does or its line of code mentions `query`, which must
    /// already be lowercase.
    pub(super) fn mentions(&self, query: &str) -> bool {
        let mentions = |text: &str| text.to_lowercase().contains(query);
        mentions(&self.title)
            || self.said.as_ref().is_some_and(|said| mentions(said.words()))
            || self.code.as_deref().is_some_and(mentions)
    }

    /// Its mark, before its name.
    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.mark = Some(mark.into_any_element());
        self
    }

    /// A word beside its name, in a pill.
    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// One line of code under its name, cut where the row ends.
    pub fn code(mut self, code: impl Into<SharedString>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// What's folded under it, which the chevron at its right opens. Whether it's open is
    /// kept by `id` for as long as the page is drawn.
    pub fn details<D: IntoElement>(
        mut self,
        id: impl Into<SharedString>,
        details: impl IntoIterator<Item = D>,
    ) -> Self {
        let details = details.into_iter().map(IntoElement::into_any_element);
        self.details = Some((id.into(), details.collect()));
        self
    }

    /// Adds a control after any added before it.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.controls.push(control.into_any_element());
        self
    }

    /// Whether it's dimmed, as a setting another turns off is; its controls say so too.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Does `clicked` on a click on its mark and words, which `id` names.
    pub fn on_click(
        mut self,
        id: impl Into<ElementId>,
        clicked: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.clicked = Some((id.into(), Box::new(clicked)));
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let (open, details) = match self.details {
            Some((id, details)) => {
                let open = window.use_keyed_state(ElementId::Name(id.clone()), cx, |_, _| false);
                (Some((id, open)), details)
            }
            None => (None, Vec::new()),
        };
        let is_open = open.as_ref().is_some_and(|(_, open)| *open.read(cx));
        let description = self.said.map(|said| said.drawn(p));
        let text = text(self.title, self.badge, self.code, description, self.disabled, p);
        let chevron = open.map(|(id, open)| chevron(&id, open, is_open, p));
        let named = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(MARK_GAP))
            .children(self.mark.map(|mark| {
                let room = div().h(px(MARK)).min_w(px(MARK)).flex_shrink_0().flex();
                room.items_center().justify_center().child(mark)
            }))
            .child(text);
        let named = match self.clicked {
            Some((id, clicked)) => {
                let selector = id.to_string();
                (named.id(id).debug_selector(|| selector).cursor_pointer())
                    .on_click(move |event, window, cx| clicked(event, window, cx))
                    .into_any_element()
            }
            None => named.into_any_element(),
        };
        let head = div()
            .min_h(px(56.))
            .px_4()
            .py(px(10.))
            .flex()
            .items_center()
            .gap_6()
            .child(named)
            .when(!self.controls.is_empty() || chevron.is_some(), |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .children(self.controls)
                        .children(chevron),
                )
            });
        div().flex().flex_col().child(head).when(is_open, |row| {
            row.child(
                div()
                    .px_4()
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .children(details),
            )
        })
    }
}

/// What a row says under its name.
enum Said {
    /// What it does.
    Does(SharedString),
    /// How what it stands for stands, a line of a checklist.
    Stands(Line),
}

impl Said {
    fn words(&self) -> &str {
        match self {
            Said::Does(description) => description,
            Said::Stands(line) => &line.words,
        }
    }

    /// It, in the quiet of the row's small words.
    fn drawn(self, p: Palette) -> Div {
        match self {
            Said::Does(description) => div().text_xs().child(description),
            Said::Stands(line) => checklist::line(&line, Scale::Small, p),
        }
        .text_color(p.muted)
    }
}

/// A row's name with the word beside it, over its line of code and what it does.
fn text(
    title: SharedString,
    badge: Option<SharedString>,
    code: Option<SharedString>,
    description: Option<Div>,
    disabled: bool,
    p: Palette,
) -> Div {
    let name = div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_sm()
                .when(disabled, |title| title.text_color(p.muted))
                .child(title),
        )
        .children(badge.map(|badge| {
            div()
                .px(px(6.))
                .rounded(px(5.))
                .border_1()
                .border_color(p.hairline)
                .text_xs()
                .text_color(p.muted)
                .child(badge)
        }));
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(name)
        .children(code.map(|code| {
            div()
                .cut()
                .font_family(p.mono)
                .text_xs()
                .text_color(p.muted)
                .child(code)
        }))
        .children(description)
}

/// The chevron at the right of a row whose details open: pressing it opens or closes them,
/// as `open` keeps.
fn chevron(id: &SharedString, open: Entity<bool>, is_open: bool, p: Palette) -> Stateful<Div> {
    let glyph = if is_open { IconName::ChevronDown } else { IconName::ChevronRight };
    let chevron = crate::button::bare(ElementId::Name(format!("{id}-opens").into()));
    #[cfg(feature = "visual-check")]
    let chevron = {
        use gpui_kit::base::ElementExt as _;
        chevron.on_prepaint(crate::visual::noting(format!("{id}-opens")))
    };
    chevron
        .debug_selector(|| format!("{id}-opens"))
        .size(px(26.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .text_color(p.muted)
        .cursor_pointer()
        .hover(|style| style.bg(p.selected))
        .on_click(move |_, _, cx| open.update(cx, |open, cx| {
            *open = !*open;
            cx.notify();
        }))
        .child(icon(glyph, 14.))
}
