//! How Set Up Environment looks (`docs/cloud.md` 6.3): its title, what an agent does and where,
//! the field for what the agent should know, and **Cancel** and **Start**.

use gpui_kit::component::input::Textarea;
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    TextStyle, Window, div, px,
};

use super::{SetUp, SetUpSheet, WIDTH};
use crate::modal::{self, Button, FOOTER, LINE, PADDING, SMALL_LINE, Tone};
use crate::theme;
use crate::wrapped::wrapped_lines;

/// How many lines the field shows.
pub(super) const ROWS: usize = 4;
/// Between one of the sheet's parts and the one before it.
const GAP: f32 = 12.;
/// How high the field is: its lines, and the room round them.
const FIELD: f32 = ROWS as f32 * LINE + 12.;
/// What the field asks.
const ASKS: &str = "Anything the agent should know?";

/// The sheet's title: "Set Up Environment for monorepo".
pub(super) fn title(setting_up: &SetUp) -> SharedString {
    format!("Set Up Environment for {}", setting_up.name).into()
}

/// What an agent does, and where: "An agent finds what monorepo needs, writes it in .koyo/ and
/// shows it runs, in a container of its own on vmi3823688. You review it and save it."
pub(super) fn body(setting_up: &SetUp) -> SharedString {
    let (name, (_, server)) = (&setting_up.name, &setting_up.server);
    format!(
        "An agent finds what {name} needs, writes it in .koyo/ and shows it runs, in a container \
         of its own on {server}. You review it and save it."
    )
    .into()
}

/// The height that fits what the sheet says of `setting_up`, its lines as they wrap in `window`.
pub(super) fn height(setting_up: &SetUp, window: &Window) -> f32 {
    let width = px(WIDTH - 2. * PADDING);
    let size = window.text_style().font_size.to_pixels(window.rem_size());
    let body = wrapped_lines(&body(setting_up), &TextStyle::default(), size, width, window);
    let title = modal::heading_height(&title(setting_up), WIDTH, window);
    2. * PADDING + title + GAP + body as f32 * LINE + GAP + SMALL_LINE + 4. + FIELD + GAP + FOOTER
}

impl Render for SetUpSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let asks = div()
            .h(px(SMALL_LINE))
            .px_1()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.muted)
            .child(ASKS);
        let field = div()
            .mt(px(4.))
            .h(px(FIELD))
            .p(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.hairline)
            .bg(p.raised)
            .child(Textarea::new(&self.words).appearance(false).disabled(self.starting));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(modal::heading(title(&self.setting_up)))
            .child(div().mt(px(GAP)).line_height(px(LINE)).child(body(&self.setting_up)))
            .child(div().mt(px(GAP)).child(asks).child(field))
            .child(div().flex_1())
            .child(
                modal::footer(self.error.clone(), p)
                    .child(modal::cancel("set-up-environment-cancel"))
                    .child(
                        Button::new("set-up-environment-start", "Start", Tone::Primary)
                            .busy(self.starting)
                            .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
                    ),
            )
    }
}
