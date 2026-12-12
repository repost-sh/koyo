//! The pieces settings pages are built from: the scrolling page column, titled sections of
//! rows, and the buttons a row's control is made of.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Div, ElementId, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled, Window, div, point, px,
};

use super::SettingsPage;
pub use super::row::SettingRow;
use super::native_slider::NativeSlider;
use crate::modal;
use crate::shell::{icon, noted};
use crate::theme::{self, Palette};

/// A settings page: its title over its sections, in a column centered in the card that
/// scrolls when it runs past the bottom.
#[derive(IntoElement)]
pub struct SettingsPageColumn {
    page: SettingsPage,
    sections: Vec<AnyElement>,
}

impl SettingsPageColumn {
    pub fn new(page: SettingsPage) -> Self {
        SettingsPageColumn {
            page,
            sections: Vec::new(),
        }
    }
}

impl ParentElement for SettingsPageColumn {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.sections.extend(elements);
    }
}

impl RenderOnce for SettingsPageColumn {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        div()
            .id(("settings-page", self.page as usize))
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .max_w(px(theme::SETTINGS_PAGE_WIDTH))
                    .mx_auto()
                    .px_8()
                    .pt(px(64.))
                    .pb(px(48.))
                    .flex()
                    .flex_col()
                    .gap(px(36.))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(self.page.title()),
                    )
                    .children(self.sections),
            )
    }
}

/// A titled card of setting rows, a hairline between each two.
#[derive(IntoElement)]
pub struct SettingsSection {
    title: SharedString,
    rows: Vec<SettingRow>,
}

impl SettingsSection {
    pub fn new(title: impl Into<SharedString>) -> Self {
        SettingsSection {
            title: title.into(),
            rows: Vec::new(),
        }
    }

    pub fn row(mut self, row: SettingRow) -> Self {
        self.rows.push(row);
        self
    }

    pub fn rows(mut self, rows: impl IntoIterator<Item = SettingRow>) -> Self {
        self.rows.extend(rows);
        self
    }

    /// What it says, a line for its title and one for each row, as a test or a visual check
    /// reads it.
    #[cfg(any(test, feature = "visual-check"))]
    pub fn words(&self) -> Vec<String> {
        let rows = self.rows.iter().map(SettingRow::words);
        std::iter::once(format!("{}:", self.title)).chain(rows).collect()
    }

    /// Whether the section's title or any of its rows mentions `query`, which must already be
    /// lowercase.
    pub fn matches(&self, query: &str) -> bool {
        self.title.to_lowercase().contains(query)
            || self.rows.iter().any(|row| row.mentions(query))
    }

    /// Its rows' titles, in the order it shows them.
    #[cfg(test)]
    pub fn titles(&self) -> Vec<&str> {
        self.rows.iter().map(SettingRow::title).collect()
    }

    /// Its row titled `title`.
    #[cfg(test)]
    pub fn titled(&self, title: &str) -> Option<&SettingRow> {
        self.rows.iter().find(|row| row.title() == title)
    }
}

impl RenderOnce for SettingsSection {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.title),
            )
            .child(
                div()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.hairline)
                    .bg(p.raised)
                    .flex()
                    .flex_col()
                    .children(self.rows.into_iter().enumerate().map(|(index, row)| {
                        div()
                            .when(index > 0, |row| {
                                row.child(div().mx_4().h(px(1.)).bg(p.hairline))
                            })
                            .child(row)
                    })),
            )
    }
}

/// How something a row names stands, at the row's right: a tick and a word once it's there, a
/// warning and a word while it isn't.
#[derive(IntoElement)]
pub struct Status {
    met: bool,
    label: SharedString,
}

impl Status {
    pub fn met(label: impl Into<SharedString>) -> Self {
        Status { met: true, label: label.into() }
    }

    pub fn missing(label: impl Into<SharedString>) -> Self {
        Status { met: false, label: label.into() }
    }
}

impl RenderOnce for Status {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let (glyph, color) = if self.met { (IconName::CircleCheck, p.added) } else { (IconName::TriangleAlert, p.modified) };
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_sm()
            .text_color(p.muted)
            .child(icon(glyph, 14.).text_color(color))
            .child(self.label)
    }
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A small rounded button with a text label, for actions a setting offers.
#[derive(IntoElement)]
pub struct PillButton {
    id: ElementId,
    label: SharedString,
    disabled: bool,
    busy: bool,
    on_click: Option<ClickHandler>,
}

impl PillButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        PillButton {
            id: id.into(),
            label: label.into(),
            disabled: false,
            busy: false,
            on_click: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Spins in place of the label while its action runs, taking no clicks, as a dialog's
    /// button does (`modal::Button::busy`).
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for PillButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let named = format!("pill-{}", self.id);
        let pill = pill(self.id.clone(), self.disabled, p)
            .debug_selector(|| self.id.to_string())
            .when_some(self.on_click.filter(|_| !self.disabled && !self.busy), |pill, handler| {
                pill.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .relative()
            .child(div().when(self.busy, Styled::invisible).child(self.label))
            .when(self.busy, |pill| pill.child(modal::spinner(p.text)));
        noted(pill, || named)
    }
}

/// A pill naming the current choice; pressing it lists the choices in a native menu below it.
/// One that shows a glyph alone lists what can be done with its row.
#[derive(IntoElement)]
pub struct MenuButton {
    id: ElementId,
    label: SharedString,
    glyph: Option<IconName>,
    menu: Rc<dyn Fn(&App) -> NativeMenu>,
}

impl MenuButton {
    /// `menu` builds the menu when it opens, so its checkmarks show the choice at that moment.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        menu: impl Fn(&App) -> NativeMenu + 'static,
    ) -> Self {
        MenuButton {
            id: id.into(),
            label: label.into(),
            glyph: None,
            menu: Rc::new(menu),
        }
    }

    /// A button that shows `glyph` alone, and opens the menu `menu` builds.
    pub fn glyph(
        id: impl Into<ElementId>,
        glyph: IconName,
        menu: impl Fn(&App) -> NativeMenu + 'static,
    ) -> Self {
        MenuButton {
            id: id.into(),
            label: SharedString::default(),
            glyph: Some(glyph),
            menu: Rc::new(menu),
        }
    }
}

impl RenderOnce for MenuButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measured = bounds.clone();
        let menu = self.menu;
        pill(self.id, false, p)
            .on_click(move |_, window, cx| {
                let below = bounds.get().bottom_left() + point(px(0.), px(4.));
                menu(cx).show(below, window, cx);
            })
            .map(|pill| match self.glyph {
                Some(glyph) => pill.px(px(6.)).child(icon(glyph, 14.).text_color(p.muted)),
                None => pill
                    .gap_1()
                    .pr(px(6.))
                    .child(self.label)
                    .child(icon(IconName::ChevronDown, 12.).text_color(p.muted)),
            })
            .on_prepaint(move |bounds, _, _| measured.set(bounds))
    }
}

fn pill(id: ElementId, disabled: bool, p: Palette) -> Stateful<Div> {
    crate::button::bare(id)
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(7.))
        .border_1()
        .border_color(p.hairline)
        .bg(p.raised)
        .text_sm()
        .when(disabled, |pill| pill.text_color(p.muted))
        .when(!disabled, |pill| {
            pill.cursor_pointer().hover(|style| style.bg(p.selected))
        })
}

/// A row named and described by `said`, set by `slider` between the words `ends` say.
pub fn slider(
    said: (&'static str, &'static str),
    slider: NativeSlider,
    ends: (&'static str, &'static str),
) -> SettingRow {
    SettingRow::new(said.0)
        .description(said.1)
        .control(slider.ends(ends.0, ends.1))
}
