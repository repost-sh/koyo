//! The accounts' panel: on a menu's glass, anchored to the button and opening away from it, as
//! `chat/composer/context.rs`'s does.
//!
//! The accounts by provider, each group under its provider's mark, small and quiet where the
//! emails start. An account a block: its email, strong, the dot lit for the account in use, with
//! a Google profile's plan as a badge; then a line per window (the week, the five hours when
//! reported, each limit of some models alone): its name, a bar coloured by how near the line it
//! is, the percent, and how long until it resets; last, quiet, when the week resets and how old
//! the reading is. A click on another account makes it the one in use: a Claude account for
//! every device of the pool.
//!
//! Each part is made with how tall it's drawn, so the window it opens in, and fits as it changes,
//! is sized by the code that draws it. It keeps a copy of what it shows, taken again as the
//! accounts change, so it's drawn without reading them.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Context, Div, Entity, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString, Size,
    Stateful, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
    relative, size,
};
use koyo_accounts::oauth::format_countdown;

use super::mark::mark;
use super::model::{Bar, LINE as USED_LINE, Provider, Row, View};
use super::{Accounts, words};
use crate::cut::Cut;
use crate::menu::{self, MenuBody};
use crate::theme::{self, Palette};
use crate::wrapped::wrapped_lines;

/// What the panel holds, inside the menu's padding (`MenuBody`).
pub(super) const WIDTH: f32 = 310.;
/// Round an account's block.
const INSET_X: f32 = 10.;
const INSET_Y: f32 = 8.;
/// A provider's mark over its accounts, and how tall it's drawn.
const MARK: f32 = 14.;
/// Under the mark, to its first account's block, whose tint under the pointer never meets it.
const UNDER_MARK: f32 = 4.;
/// How far an email's letters are into its line.
const EMAIL_INK: f32 = 4.;
/// Over the mark: the panel's edge is as far over it as the first email's letters are under it.
const OVER_MARK: f32 = UNDER_MARK + INSET_Y + EMAIL_INK - menu::PADDING;
/// The email's line, and the type of it.
const HEADER: f32 = 18.;
const TITLE_SIZE: Pixels = px(13.);
/// The active account's dot, and the gap after it: what everything under the email is indented
/// by, so it lines up with the email.
const DOT: f32 = 6.;
const DOT_GAP: f32 = 8.;
const INDENT: f32 = DOT + DOT_GAP;
/// The small print, and the width it wraps at under an email or as a note.
const SMALL_SIZE: Pixels = px(11.);
const LINE: f32 = 15.;
const SMALL_WIDTH: f32 = WIDTH - 2. * INSET_X - INDENT;
/// A window's line, and the gap above the first.
const WINDOW: f32 = 18.;
/// The most a window's name takes of its line, so its bar keeps room; a name wider is cut.
const NAME_MOST: f32 = 120.;
const WINDOWS_GAP: f32 = 4.;
/// Over an account's status.
const STATUS_GAP: f32 = 2.;
const RULE: f32 = 1.;
/// How far under its line a window turns amber.
const NEAR_LINE: f64 = 15.;

/// A part of the panel and how tall it's drawn.
type Part = (AnyElement, f32);

pub struct AccountsPanel {
    accounts: Entity<Accounts>,
    view: View,
    /// The window it opens over, which a switch that didn't happen is told over.
    over: AnyWindowHandle,
    _observing: Subscription,
}

impl AccountsPanel {
    pub fn new(
        accounts: &Entity<Accounts>,
        view: View,
        over: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let observing = cx.observe(accounts, |panel, accounts, cx| {
            panel.view = accounts.read(cx).view.clone();
            cx.notify();
        });
        AccountsPanel {
            accounts: accounts.clone(),
            view,
            over,
            _observing: observing,
        }
    }

    /// The panel's parts, top to bottom: each provider's mark and its accounts, a rule between
    /// two accounts and between two groups.
    fn parts(&self, window: &Window, cx: &App) -> Vec<Part> {
        let p = theme::palette(cx);
        let now = super::now();
        let view = &self.view;
        let rule = || {
            let rule = div().mx(px(INSET_X)).h(px(RULE)).bg(p.hairline);
            (rule.into_any_element(), RULE)
        };
        let names = names_width(view, window);
        let mut parts = Vec::new();
        for (index, group) in view.groups().into_iter().enumerate() {
            if index > 0 {
                parts.push(rule());
            }
            parts.push(heading(group.provider, p));
            for (index, row) in group.rows.into_iter().enumerate() {
                if index > 0 {
                    parts.push(rule());
                }
                parts.push(self.row(row, (now, names), window, p));
            }
        }
        parts
    }

    /// `row`'s block, as of `now` with its windows' names `names` wide, which a click makes the
    /// account in use when it isn't.
    fn row(&self, row: &Row, (now, names): (f64, f32), window: &Window, p: Palette) -> Part {
        let switchable = !row.in_use;
        let (block, height) = account(row, (now, names), window, p);
        let block = block.when(switchable, |block| {
            let (accounts, row, over) = (self.accounts.clone(), row.clone(), self.over);
            block
                .cursor_pointer()
                .hover(move |block| block.bg(p.hover))
                .on_click(move |_, _, cx| {
                    accounts.update(cx, |accounts, cx| accounts.pick(&row, over, cx));
                })
        });
        (block.into_any_element(), height)
    }
}

impl MenuBody for AccountsPanel {
    fn hears(&mut self, _: &str, _: &mut Context<Self>) -> bool {
        false
    }

    fn extent(&self, window: &Window, cx: &App) -> Size<Pixels> {
        let height: f32 = self
            .parts(window, cx)
            .iter()
            .map(|(_, height)| height)
            .sum();
        size(px(WIDTH), px(height))
    }
}

impl Render for AccountsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parts = self.parts(window, cx).into_iter().map(|(part, _)| part);
        let end = div().debug_selector(|| "accounts-panel-end".to_owned());
        let panel = div().size_full().flex().flex_col();
        panel.children(parts).child(end)
    }
}

/// Small print of `text`, muted and wrapping, with how tall it's drawn in `window`.
fn small(text: impl Into<SharedString>, window: &Window, p: Palette) -> (Div, f32) {
    let text = text.into();
    let lines = wrapped_lines(
        &text,
        &window.text_style(),
        SMALL_SIZE,
        px(SMALL_WIDTH),
        window,
    );
    let shown = div()
        .text_size(SMALL_SIZE)
        .line_height(px(LINE))
        .text_color(p.muted)
        .child(text);
    (shown, LINE * lines as f32)
}

/// How wide the windows' names are drawn, one width for every account's so their bars line up:
/// the widest name in the panel, measured in `window`'s own text before it's drawn, up to
/// [`NAME_MOST`].
fn names_width(view: &View, window: &Window) -> f32 {
    let style = window.text_style();
    let width = |name: &SharedString| {
        let run = style.to_run(name.len());
        let shaped = (window.text_system()).shape_line(name.clone(), SMALL_SIZE, &[run], None);
        shaped.width.ceil().as_f32()
    };
    let bars = view.rows.iter().flat_map(|row| &row.bars);
    bars.map(|bar| width(&bar.label)).fold(0., f32::max).min(NAME_MOST)
}

/// The colour of a window used `percent`, against `line`: `calm` well under it,
/// amber within [`NEAR_LINE`] of it, red at it; muted when unknown.
pub(super) fn level(percent: Option<f64>, line: f64, calm: Hsla, p: Palette) -> Hsla {
    match percent {
        None => p.muted,
        Some(used) if used >= line => p.danger,
        Some(used) if used >= line - NEAR_LINE => p.working,
        Some(_) => calm,
    }
}

/// `provider`'s mark over its accounts, in the muted grey of the small print, its left edge
/// where the emails start, as far from the panel's edge over it as from the first email's
/// letters under it.
fn heading(provider: Provider, p: Palette) -> Part {
    let mark = mark(provider, MARK)
        .debug_selector(move || format!("accounts-mark-{provider:?}"))
        .text_color(p.muted);
    let heading = div()
        .flex()
        .pl(px(INSET_X + INDENT))
        .pt(px(OVER_MARK))
        .pb(px(UNDER_MARK))
        .child(mark);
    (heading.into_any_element(), OVER_MARK + MARK + UNDER_MARK)
}

/// The dot before an account's email, lit for the account in use.
pub(crate) fn dot(lit: bool, p: Palette) -> Div {
    div()
        .flex_shrink_0()
        .size(px(DOT))
        .rounded_full()
        .when(lit, |dot| dot.bg(p.accent))
}

/// An email's line: the dot, lit for the account in use, the email, and what's at its end.
fn header(email: SharedString, lit: bool, end: Option<AnyElement>, p: Palette) -> Div {
    let dot = dot(lit, p);
    let email = div()
        .flex_1()
        .min_w_0()
        .cut()
        .text_size(TITLE_SIZE)
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.text)
        .child(email);
    div()
        .h(px(HEADER))
        .flex()
        .items_center()
        .gap(px(DOT_GAP))
        .child(dot)
        .child(email)
        .children(end)
}

/// The plan, as a badge beside the email.
fn badge(plan: SharedString, p: Palette) -> AnyElement {
    div()
        .flex_shrink_0()
        .h(px(16.))
        .px(px(6.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .bg(p.accent.opacity(0.2))
        .text_color(p.accent)
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(plan)
        .into_any_element()
}

/// An account's block as of `now`: its email and plan, a line per window, its name `names` wide,
/// its status.
fn account(
    row: &Row,
    (now, names): (f64, f32),
    window: &Window,
    p: Palette,
) -> (Stateful<Div>, f32) {
    let badge = row.plan.clone().map(|plan| badge(plan, p));
    let windows = (!row.bars.is_empty()).then(|| {
        div().pt(px(WINDOWS_GAP)).children(
            row.bars
                .iter()
                .map(|bar| bar_line(&bar.as_of(now), (now, names), p)),
        )
    });
    let (status, status_height) = small(words::status(row, now), window, p);
    let email = row.email.clone();
    let block = div()
        .id(SharedString::from(format!("accounts-row-{}", row.number)))
        .debug_selector(move || format!("accounts-row-{email}"))
        .px(px(INSET_X))
        .py(px(INSET_Y))
        .rounded(px(8.))
        .child(header(row.email.clone(), row.in_use, badge, p))
        .children(windows)
        .child(status.pt(px(STATUS_GAP)).pl(px(INDENT)));
    let windows = if row.bars.is_empty() {
        0.
    } else {
        WINDOWS_GAP + row.bars.len() as f32 * WINDOW
    };
    let height = 2. * INSET_Y + HEADER + windows + STATUS_GAP + status_height;
    (block, height)
}

/// A window's line as of `now`: its name, `names` wide, its bar, the percent, the time to its
/// reset.
fn bar_line(bar: &Bar, (now, names): (f64, f32), p: Palette) -> Div {
    let colour = level(bar.percent, USED_LINE, p.accent, p);
    let full = bar.percent.unwrap_or(0.).clamp(0., 100.) as f32 / 100.;
    let track = div()
        .flex_1()
        .h(px(5.))
        .rounded_full()
        .bg(p.text.opacity(0.1))
        .child(div().h_full().w(relative(full)).rounded_full().bg(colour));
    let percent_colour = match bar.percent {
        None => p.muted,
        Some(used) if used >= USED_LINE => p.danger,
        Some(_) => p.text,
    };
    div()
        .h(px(WINDOW))
        .pl(px(INDENT))
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(SMALL_SIZE)
        .child(
            div()
                .w(px(names))
                .flex_shrink_0()
                .text_color(p.muted)
                .cut()
                .child(bar.label.clone()),
        )
        .child(track)
        .child(
            div()
                .w(px(34.))
                .flex()
                .justify_end()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(percent_colour)
                .child(words::percent(bar)),
        )
        .child(
            div()
                .w(px(46.))
                .flex()
                .justify_end()
                .text_color(p.muted)
                .children(bar.resets_at.map(|at| format_countdown(at - now))),
        )
}
