//! How the launcher looks, after Codex's new tab: the field, the kind's icon on its left and,
//! for a chat, where it opens (`chat_in`); under it a tile for each kind of tab it opens, all
//! in greys, the one Enter opens lit, which Tab and ⇧Tab go through and a click opens; then a
//! row for each thing found, its icon, its title with what matched in the accent colour, its
//! address dimmed after it, and what picking it does at its end. The row picked that the
//! history holds has a × that forgets it. Where only a page opens, the field is alone. In a
//! pane the field is a rounded bar and the rows a card under the tiles; floating, the window
//! is the card, and grows and shrinks with the rows.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, Window, div, img, px,
};

use super::chat_in::ChatIn;
use super::rows::{Act, Glyph, Row};
use super::view::{FIELD, LIST_PADDING, Launcher, ROW, Seat, TILE, height};
use super::{
    AcceptSuggestion, Kind, NewTab, NextKind, OpenAddress, PreviousChatPlace, PreviousKind,
    RemoveFromHistory,
};
use crate::cut::Cut;
use crate::list::{SelectNext, SelectPrevious, styled};
use crate::modal;
use crate::pane::{close_button, tab_button};
use crate::providers;
use crate::shell::{self, cut_to_fit, icon};
use crate::theme::{self, Palette};

/// The size of a row's icon, and the floating field's text and the pane's.
const GLYPH: f32 = 16.;
const FLOATING_TEXT: f32 = 18.;
const PANE_TEXT: f32 = 14.;
/// How high the field is in a pane, and the room between it, the tiles and the rows there.
const PANE_FIELD: f32 = 44.;
const PANE_GAP: f32 = 16.;
/// How much of the text's colour a chosen tile is filled with: plainly apart from the others,
/// filled in `raised`, in either appearance.
const CHOSEN: f32 = 0.14;

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tiled = self.here.offers_kinds();
        let fits = height(self.rows.len(), tiled);
        if self.seat == Seat::Floating && (fits - self.fitted).abs() >= 0.5 {
            self.fitted = fits;
            crate::popup::fit_height(fits, window);
        }
        let p = theme::palette(cx);
        let rows: Vec<AnyElement> = (0..self.rows.len()).map(|at| self.row(at, p, cx)).collect();
        let list = (!rows.is_empty())
            .then(|| div().flex().flex_col().p(px(LIST_PADDING)).children(rows));
        let field = self.field(p, cx);
        let launcher = self.keys(div(), cx).flex().flex_col().text_color(p.text);
        match self.seat {
            Seat::Floating => launcher
                .size_full()
                .child(field)
                .when(tiled, |launcher| launcher.child(self.tiles(p, cx).px(px(12.)).pb(px(12.))))
                .children(list.map(|list| {
                    div().child(div().h(px(1.)).bg(p.hairline)).child(list)
                })),
            Seat::Pane(_) => launcher
                .w_full()
                .gap(px(PANE_GAP))
                .child(field)
                .when(tiled, |launcher| launcher.child(self.tiles(p, cx)))
                .children(list.map(|list| {
                    div().rounded(px(16.)).bg(p.raised).overflow_hidden().child(list)
                })),
        }
    }
}

impl Launcher {
    /// What the launcher does with its keys.
    fn keys(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.key_context("Launcher")
            .on_action(cx.listener(|this, _: &NextKind, window, cx| this.step_kind(1, window, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousKind, window, cx| this.step_kind(-1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.step(-1, cx)))
            .on_action(
                cx.listener(|this, _: &AcceptSuggestion, window, cx| this.accept(window, cx)),
            )
            .on_action(cx.listener(|this, _: &PreviousChatPlace, _, cx| this.previous_chat_place(cx)))
            .on_action(cx.listener(|this, _: &RemoveFromHistory, _, cx| this.remove_selected(cx)))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| match this.seat {
                Seat::Floating => modal::dismiss(window, cx),
                Seat::Pane(_) => this.select_all(window, cx),
            }))
            .on_action(cx.listener(|this, _: &OpenAddress, window, cx| this.select_all(window, cx)))
    }

    /// The field, the kind's icon on its left and where a chat opens after it: the window's top
    /// floating, a rounded bar in a pane.
    fn field(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let (high, text) = match self.seat {
            Seat::Floating => (FIELD, FLOATING_TEXT),
            Seat::Pane(_) => (PANE_FIELD, PANE_TEXT),
        };
        let input = Input::new(&self.input)
            .appearance(false)
            .ink(p.text, p.muted)
            .text_size(px(text))
            .line_height(px(text + 6.))
            .h(px(high - 16.))
            .flex_1();
        let field = div()
            .debug_selector(|| "launcher-field".into())
            .h(px(high))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().flex_shrink_0().text_color(p.muted).child(kind_icon(self.kind, GLYPH)))
            .children(self.chat_in(cx).map(|place| chat_place(place, p, cx)))
            .child(input);
        match self.seat {
            Seat::Floating => field.px(px(16.)),
            Seat::Pane(_) => field.px(px(18.)).rounded_full().bg(p.raised),
        }
    }

    /// A tile for each kind, the one Enter opens lit.
    fn tiles(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let tiles = Kind::ALL.map(|kind| tile(kind, kind == self.kind, p, cx));
        div()
            .debug_selector(|| "launcher-tiles".into())
            .flex()
            .gap(px(8.))
            .children(tiles)
    }

    /// Row `at`, picked when clicked.
    fn row(&self, at: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(at) else {
            return div().into_any_element();
        };
        let selected = self.selected == Some(at);
        let removable = selected && row.entry.is_some();
        shell::row(("launcher-row", at), selected, p)
            .h(px(ROW))
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(8.))
            .child(glyph(row, p, cx))
            .child(text(row, p))
            .children(row.hint.map(|hint| {
                hint_of(hint, matches!(row.act, Act::Switch(_) | Act::ShowTerminal(_)), selected, p)
            }))
            .when(removable, |line| {
                line.child(self.remove_button(at, row, p, cx))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.pick(Some(at), window, cx)))
            .into_any_element()
    }

    /// The × that forgets what row `at` shows.
    fn remove_button(
        &self,
        at: usize,
        row: &Row,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entry = row.entry.clone();
        close_button(("launcher-remove", at), p)
            .debug_selector(|| "launcher-remove".into())
            .text_color(p.muted)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some((kind, text)) = &entry {
                    this.remove(*kind, text, cx);
                }
            }))
    }
}

/// Where the new chat opens, `place`: the agent's mark and name, between the arrows that go to
/// the place before and the one after, as ← and → do.
fn chat_place(place: ChatIn, p: Palette, cx: &mut Context<Launcher>) -> impl IntoElement + use<> {
    let arrow = |id: &'static str, glyph: IconName, by: isize, cx: &mut Context<Launcher>| {
        tab_button(id, p)
            .debug_selector(|| id.into())
            .text_color(p.muted)
            .cursor_pointer()
            .child(icon(glyph, 12.))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.step_chat_in(by, cx);
            }))
    };
    div()
        .debug_selector(|| "launcher-chat-in".into())
        .h(px(28.))
        .px(px(4.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(4.))
        .rounded_full()
        .bg(p.raised)
        .text_sm()
        .child(arrow("launcher-chat-in-previous", IconName::ChevronLeft, -1, cx))
        .child(providers::icon(place.provider.word(), 14., cx))
        .child(place.label())
        .child(arrow("launcher-chat-in-next", IconName::ChevronRight, 1, cx))
}

/// The icon of `kind`, `size` points square: the Editor's mark, or the kind's icon.
fn kind_icon(kind: Kind, size: f32) -> AnyElement {
    match kind.mark() {
        Some(mark) => img(mark).size(px(size)).flex_shrink_0().into_any_element(),
        None => icon(kind.icon(), size).into_any_element(),
    }
}

/// The tile of `kind`: its icon over its name, a step lighter while it's the kind Enter opens
/// (`chosen`). Clicked, it opens.
fn tile(kind: Kind, chosen: bool, p: Palette, cx: &mut Context<Launcher>) -> impl IntoElement + use<> {
    let name = kind.label();
    div()
        .id(name)
        .debug_selector(move || format!("launcher-tile-{name}"))
        .flex_1()
        .min_w_0()
        .h(px(TILE))
        .p(px(10.))
        .flex()
        .flex_col()
        .justify_between()
        .rounded(px(12.))
        .cursor_pointer()
        .text_xs()
        .map(|tile| {
            if chosen {
                tile.bg(p.text.opacity(CHOSEN)).text_color(p.text)
            } else {
                (tile.bg(p.raised).text_color(p.muted))
                    .hover(|tile| tile.bg(p.selected).text_color(p.text))
            }
        })
        .child(kind_icon(kind, 14.))
        .child(div().cut().child(name))
        .on_click(cx.listener(move |this, _, window, cx| this.open_kind(kind, window, cx)))
}

/// A row's icon: the page's own, its site's once read, or the kind's.
fn glyph(row: &Row, p: Palette, cx: &App) -> AnyElement {
    let (image, name) = match &row.glyph {
        Glyph::Image(image) => (Some(image.clone()), IconName::Globe),
        Glyph::Site(url) => (crate::history::icon(url, cx), IconName::Globe),
        Glyph::Icon(name) => (None, *name),
    };
    match image {
        Some(image) => {
            let width = providers::favicon_width(&image, GLYPH);
            img(image)
                .h(px(GLYPH))
                .w(px(width))
                .flex_shrink_0()
                .into_any_element()
        }
        None => icon(name, GLYPH)
            .text_color(p.muted)
            .flex_shrink_0()
            .into_any_element(),
    }
}

/// A row's title, its detail dimmed after it, cut short together to fit.
fn text(row: &Row, p: Palette) -> impl IntoElement {
    let detail = (!row.detail.is_empty()).then(|| {
        div()
            .flex()
            .min_w_0()
            .text_color(p.muted)
            .child(" — ")
            .child(cut_to_fit(styled(
                &row.detail,
                &row.detail_matched,
                p.accent,
            )))
    });
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .text_sm()
        .child(
            cut_to_fit(styled(&row.title, &row.title_matched, p.accent))
                .flex_shrink_0()
                .max_w_full(),
        )
        .children(detail)
}

/// What picking a row does, at its end: plain, and brighter on the row picked; an arrow after
/// it for a switch to a tab.
fn hint_of(hint: &'static str, switch: bool, selected: bool, p: Palette) -> impl IntoElement {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(4.))
        .text_xs()
        .text_color(if selected { p.text } else { p.muted })
        .child(hint)
        .when(switch, |hint| hint.child(icon(IconName::ArrowRight, 12.)))
}
