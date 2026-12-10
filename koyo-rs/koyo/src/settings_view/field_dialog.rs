//! A dialog asking for one value: a heading, a note, the field and Save. Enter saves too;
//! what's typed is checked and kept by the page that asks, its refusal shown as the note. The
//! dialog is as high as its heading and note wrap to, and a secret shows as dots.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, TextStyle, Window, div,
    px,
};

use crate::modal::{self, Button, Tone};
use crate::theme;
use crate::wrapped::wrapped_lines;

#[cfg(test)]
mod tests;

const WIDTH: f32 = 380.;
/// The note's words, the dialog's small ones.
const NOTE_SIZE: f32 = 12.;
/// Between the heading and the note.
const NOTE_GAP: f32 = 4.;
/// Above the field, and below it before the buttons.
const FIELD_GAP: f32 = 14.;

/// Keeps what's typed, trimmed, or says why it can't be kept.
pub type Save = Box<dyn Fn(&str, &mut App) -> Result<(), SharedString>>;

/// What a field dialog asks for.
pub struct Field {
    /// Its buttons' ids.
    pub ids: [&'static str; 2],
    pub title: &'static str,
    pub note: SharedString,
    pub placeholder: Option<&'static str>,
    pub value: String,
    /// Whether what's typed is a secret, which shows as dots.
    pub secret: bool,
    pub save: Save,
}

/// Opens the dialog for `field` over `window`.
pub fn open(field: Field, window: &mut Window, cx: &mut App) {
    let height = height(field.title, &field.note, window);
    modal::open(WIDTH, height, window, cx, |window, cx| {
        FieldDialog::new(field, height, window, cx)
    });
}

/// The height of a dialog headed `title` saying `note` under it, as their words wrap.
fn height(title: &'static str, note: &SharedString, window: &Window) -> f32 {
    let title = modal::heading_height(&title.into(), WIDTH, window);
    let across = px(WIDTH - 2. * modal::PADDING);
    let note = wrapped_lines(note, &TextStyle::default(), px(NOTE_SIZE), across, window);
    let note = note as f32 * modal::SMALL_LINE;
    2. * modal::PADDING + title + NOTE_GAP + note + 2. * FIELD_GAP + modal::FIELD + modal::FOOTER
}

struct FieldDialog {
    field: Field,
    input: Entity<InputState>,
    refused: Option<SharedString>,
    /// The height the dialog was last fitted to.
    fitted: f32,
    _subscription: Subscription,
}

impl FieldDialog {
    fn new(field: Field, fitted: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let input = (InputState::new(window, cx).default_value(field.value.clone()))
                .masked(field.secret);
            match field.placeholder {
                Some(placeholder) => input.placeholder(placeholder),
                None => input,
            }
        });
        input.focus_handle(cx).focus(window, cx);
        let _subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.save(window, cx);
            }
        });
        FieldDialog {
            field,
            input,
            refused: None,
            fitted,
            _subscription,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.input.read(cx).value().trim().to_owned();
        match (self.field.save)(&value, cx) {
            Ok(()) => modal::dismiss(window, cx),
            Err(why) => {
                self.refused = Some(why);
                cx.notify();
            }
        }
    }
}

impl Render for FieldDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let note = self
            .refused
            .clone()
            .unwrap_or_else(|| self.field.note.clone());
        let fits = height(self.field.title, &note, window);
        if (fits - self.fitted).abs() >= 0.5 {
            self.fitted = fits;
            modal::fit_height(fits, window, cx);
        }
        let [cancel, save] = self.field.ids;
        let note = (div().mt(px(NOTE_GAP)).text_size(px(NOTE_SIZE)))
            .line_height(px(modal::SMALL_LINE))
            .text_color(p.muted)
            .child(note);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .debug_selector(|| "field-dialog-heading".into())
                    .child(modal::heading(self.field.title)),
            )
            .child(note)
            .child(
                div()
                    .mt(px(FIELD_GAP))
                    .debug_selector(|| "field-dialog-field".into())
                    .child(modal::field(Input::new(&self.input), p)),
            )
            .child(div().flex_1())
            .child(
                modal::footer(None, p).child(modal::cancel(cancel)).child(
                    Button::new(save, "Save", Tone::Primary)
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                ),
            )
    }
}
