//! A dialog asking for one value: a heading, a note, the field, and the button that keeps what's
//! typed, Save or what keeping it does. Enter keeps it too; what's typed is checked and kept by
//! the page that asks, its refusal shown as the note. Keeping a value closes the dialog, or hands
//! what it started to the sheet it opens in the dialog's place, over the window the dialog was
//! over; Cancel closes it. The dialog is as high as its heading and note wrap to, and a secret
//! shows as dots.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, TextStyle, Window, div, px,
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
pub type Save = Box<dyn Fn(&str, &mut App) -> Result<Kept, SharedString>>;

/// Opens a sheet over the window it's given.
pub type Opens = Box<dyn FnOnce(&mut Window, &mut App)>;

/// What keeping what's typed comes to.
pub enum Kept {
    /// It's kept: the dialog closes.
    Closes,
    /// Keeping it goes on in the sheet this opens over the window it's given, the one the
    /// dialog was over, in the dialog's place.
    Opens(Opens),
}

/// What a field dialog asks for.
pub struct Field {
    /// Its buttons' ids: Cancel's, and the one that keeps what's typed.
    pub ids: [&'static str; 2],
    pub title: SharedString,
    pub note: SharedString,
    pub placeholder: Option<&'static str>,
    pub value: String,
    /// Whether what's typed is a secret, which shows as dots.
    pub secret: bool,
    /// What the button that keeps what's typed says.
    pub keeps: &'static str,
    pub save: Save,
}

/// Opens the dialog for `field` over `window`.
pub fn open(field: Field, window: &mut Window, cx: &mut App) {
    let fitted = height(&field.title, &field.note, window);
    let over = window.window_handle();
    modal::open(WIDTH, fitted, window, cx, |window, cx| {
        let (input, _subscription) = input_for(&field, window, cx);
        FieldDialog {
            field,
            input,
            refused: None,
            fitted,
            over,
            _subscription,
        }
    });
}

/// The height of a dialog headed `title` saying `note` under it, as their words wrap.
fn height(title: &SharedString, note: &SharedString, window: &Window) -> f32 {
    let title = modal::heading_height(title, WIDTH, window);
    let across = px(WIDTH - 2. * modal::PADDING);
    let note = wrapped_lines(note, &TextStyle::default(), px(NOTE_SIZE), across, window);
    let note = note as f32 * modal::SMALL_LINE;
    2. * modal::PADDING + title + NOTE_GAP + note + 2. * FIELD_GAP + modal::FIELD + modal::FOOTER
}

/// The field `field` is typed in, focused, Enter keeping what's typed.
fn input_for(
    field: &Field,
    window: &mut Window,
    cx: &mut Context<FieldDialog>,
) -> (Entity<InputState>, Subscription) {
    let input = cx.new(|cx| {
        let input = (InputState::new(window, cx).default_value(field.value.clone()))
            .masked(field.secret);
        match field.placeholder {
            Some(placeholder) => input.placeholder(placeholder),
            None => input,
        }
    });
    input.focus_handle(cx).focus(window, cx);
    let subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
        if let InputEvent::PressEnter { .. } = event {
            this.save(window, cx);
        }
    });
    (input, subscription)
}

pub(super) struct FieldDialog {
    field: Field,
    input: Entity<InputState>,
    refused: Option<SharedString>,
    /// The height the dialog was last fitted to.
    fitted: f32,
    /// The window it's over, which the sheet keeping a value opens is opened over too.
    over: AnyWindowHandle,
    _subscription: Subscription,
}

impl FieldDialog {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.input.read(cx).value().trim().to_owned();
        match (self.field.save)(&value, cx) {
            Ok(Kept::Closes) => modal::dismiss(window, cx),
            Ok(Kept::Opens(opens)) => {
                let over = self.over;
                modal::dismiss(window, cx);
                cx.defer(move |cx| {
                    if over.update(cx, |_, window, cx| opens(window, cx)).is_err() {
                        log::warn!("the window a dialog was over closed before what it opens");
                    }
                });
            }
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
        let fits = height(&self.field.title, &note, window);
        if (fits - self.fitted).abs() >= 0.5 {
            self.fitted = fits;
            modal::fit_height(fits, window, cx);
        }
        let [cancel, keep] = self.field.ids;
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
                    .child(modal::heading(self.field.title.clone())),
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
                    Button::new(keep, self.field.keeps, Tone::Primary)
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                ),
            )
    }
}
