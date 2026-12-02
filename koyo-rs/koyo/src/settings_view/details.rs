//! What a row of a settings page that opens folds away, and what's set there: each thing
//! under its name, a choice of two or three side by side, text typed in place, and a list of
//! words as chips.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, Context, Div, ElementId, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};

use crate::settings;
use crate::shell::icon;
use crate::theme::{self, Palette};

/// One thing set under a row that opens: its name, and what sets it, beside the name or
/// under it at the row's full width. A heading names the ones after it.
#[derive(IntoElement)]
pub struct DetailRow {
    label: SharedString,
    heading: bool,
    beside: Vec<AnyElement>,
    under: Option<AnyElement>,
}

impl DetailRow {
    pub fn new(label: impl Into<SharedString>) -> Self {
        DetailRow {
            label: label.into(),
            heading: false,
            beside: Vec::new(),
            under: None,
        }
    }

    /// A heading over the things set after it.
    pub fn heading(label: impl Into<SharedString>) -> Self {
        DetailRow {
            heading: true,
            ..DetailRow::new(label)
        }
    }

    /// Adds a control at the right of its name, after any added before it.
    pub fn beside(mut self, control: impl IntoElement) -> Self {
        self.beside.push(control.into_any_element());
        self
    }

    /// Puts `content` under its name, as wide as the row.
    pub fn under(mut self, content: impl IntoElement) -> Self {
        self.under = Some(content.into_any_element());
        self
    }
}

impl RenderOnce for DetailRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        if self.heading {
            let line = div().mt(px(10.)).pt(px(12.)).pb(px(2.)).border_t_1();
            return line.border_color(p.hairline).text_sm().child(self.label);
        }
        div()
            .py(px(6.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .min_h(px(26.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_sm().text_color(p.muted).child(self.label))
                    .children(self.beside),
            )
            .children(self.under)
    }
}

/// A choice among a few, side by side in one pill, the one chosen raised: each segment's
/// name, whether it's the one chosen, and what picking it does.
#[derive(IntoElement)]
pub struct Segmented {
    id: SharedString,
    segments: Vec<(&'static str, bool, Box<dyn Action>)>,
}

impl Segmented {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Segmented {
            id: id.into(),
            segments: Vec::new(),
        }
    }

    pub fn segment(mut self, name: &'static str, chosen: bool, pick: Box<dyn Action>) -> Self {
        self.segments.push((name, chosen, pick));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let id = self.id;
        let segments = self.segments.into_iter().enumerate();
        div()
            .h(px(26.))
            .p(px(2.))
            .flex()
            .items_center()
            .rounded(px(7.))
            .border_1()
            .border_color(p.hairline)
            .bg(p.sunken)
            .text_sm()
            .children(segments.map(|(at, (name, chosen, pick))| {
                div()
                    .id(ElementId::NamedInteger(id.clone(), at as u64))
                    .h_full()
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .when(chosen, |segment| segment.bg(p.selected))
                    .when(!chosen, |segment| {
                        segment.text_color(p.muted).cursor_pointer().on_click(
                            move |_, window, cx| window.dispatch_action(pick.boxed_clone(), cx),
                        )
                    })
                    .child(name)
            }))
    }
}

/// Reads what a field shows from the settings.
pub type Read = Rc<dyn Fn(&App) -> String>;
/// Keeps what was typed in a field, trimmed, or says why it can't be kept.
pub type Write = Rc<dyn Fn(&str, &mut App) -> Result<(), SharedString>>;

/// Text typed in place: it shows what `read` reads, and Return or leaving the field has
/// `write` keep what's typed. What can't be kept stays typed, with why under it.
#[derive(IntoElement)]
pub struct InlineField {
    id: SharedString,
    read: Read,
    write: Write,
    placeholder: SharedString,
    width: Option<f32>,
}

impl InlineField {
    pub fn new(
        id: impl Into<SharedString>,
        read: impl Fn(&App) -> String + 'static,
        write: impl Fn(&str, &mut App) -> Result<(), SharedString> + 'static,
    ) -> Self {
        InlineField {
            id: id.into(),
            read: Rc::new(read),
            write: Rc::new(write),
            placeholder: SharedString::default(),
            width: None,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// As wide as `width`, where it's as wide as its row unless told.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
}

/// A field's input, kept while the field is drawn, and why what's typed wasn't kept.
struct Field {
    input: Entity<InputState>,
    /// What the input shows while it's empty, which may change while the field is drawn.
    placeholder: SharedString,
    refused: Option<SharedString>,
    read: Read,
    write: Write,
    _typed: Subscription,
    _settings: Subscription,
}

impl Field {
    fn new(field: &InlineField, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (shown, placeholder) = ((field.read)(cx), field.placeholder.clone());
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(shown)
                .placeholder(placeholder)
        });
        let typed = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.keep(window, cx),
            InputEvent::Change | InputEvent::Focus => {}
        });
        let followed = settings::observe_in(window, cx, |this: &mut Field, window, cx| {
            if !this.input.focus_handle(cx).is_focused(window) {
                this.refused = None;
                this.show(window, cx);
                cx.notify();
            }
        });
        Field {
            input,
            placeholder: field.placeholder.clone(),
            refused: None,
            read: field.read.clone(),
            write: field.write.clone(),
            _typed: typed,
            _settings: followed,
        }
    }

    /// Shows `placeholder` while the input is empty, from now on.
    fn hint(&mut self, placeholder: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.placeholder.clone_from(&placeholder);
        self.input.update(cx, |input, cx| input.set_placeholder(placeholder, window, cx));
    }

    /// Shows what the settings hold, in place of what's typed.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = (self.read)(cx);
        if *self.input.read(cx).value() != *held {
            self.input.update(cx, |input, cx| input.set_value(held, window, cx));
        }
    }

    /// Keeps what's typed, if it isn't what the settings hold already, and shows it as kept.
    fn keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().trim().to_owned();
        self.refused = if typed == (self.read)(cx) {
            None
        } else {
            (self.write)(&typed, cx).err()
        };
        if self.refused.is_none() {
            self.show(window, cx);
        }
        cx.notify();
    }
}

impl RenderOnce for InlineField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let id = ElementId::Name(self.id.clone());
        let field = window.use_keyed_state(id, cx, |window, cx| Field::new(&self, window, cx));
        let (input, refused) = {
            let field = field.read(cx);
            (field.input.clone(), field.refused.clone())
        };
        if field.read(cx).placeholder != self.placeholder {
            let placeholder = self.placeholder.clone();
            field.update(cx, |field, cx| field.hint(placeholder, window, cx));
        }
        let edge = if refused.is_some() { p.danger } else { p.hairline };
        div()
            .map(|field| match self.width {
                Some(width) => field.w(px(width)),
                None => field.w_full(),
            })
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .debug_selector(|| self.id.to_string())
                    .h(px(28.))
                    .px(px(2.))
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(edge)
                    .bg(p.sunken)
                    .font_family(p.mono)
                    .text_sm()
                    .child(Input::new(&input).appearance(false).flex_1()),
            )
            .children(refused.map(|why| div().text_xs().text_color(p.danger).child(why)))
    }
}

/// `words` as chips in a line that wraps, each taken out by its ×, which does what `remove`
/// makes for its place, and `add` after them, which takes more.
pub fn chips(
    id: &SharedString,
    words: &[String],
    remove: impl Fn(usize) -> Box<dyn Action>,
    add: InlineField,
    p: Palette,
) -> Div {
    let chip = |(at, word): (usize, &String)| {
        let gone = remove(at);
        div()
            .h(px(24.))
            .pl(px(8.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(p.wash_line)
            .bg(p.wash)
            .font_family(p.mono)
            .text_xs()
            .child(word.clone())
            .child(
                div()
                    .id(ElementId::NamedInteger(id.clone(), at as u64))
                    .debug_selector(|| format!("{id}-{at}"))
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .text_color(p.muted)
                    .cursor_pointer()
                    .hover(|style| style.bg(p.hover))
                    .on_click(move |_, window, cx| window.dispatch_action(gone.boxed_clone(), cx))
                    .child(icon(IconName::X, 10.)),
            )
    };
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .children(words.iter().enumerate().map(chip))
        .child(add)
}
