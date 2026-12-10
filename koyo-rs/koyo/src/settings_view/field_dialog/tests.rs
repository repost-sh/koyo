//! A field dialog with a note of several lines: as high as its heading and note wrap to, the
//! field between the note and the buttons, the buttons at the padding. And one asking for a
//! secret: shown as dots, a refusal said in place of the note, and what keeping it starts handed
//! to the sheet it opens in the dialog's place, over the window the dialog was over.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, IntoElement, Render, TestAppContext,
    VisualTestContext, Window, div, px,
};

use super::{Field, FieldDialog, Kept, open};
use crate::modal;
use crate::test_support::shell_on;

#[gpui_kit::test]
fn a_field_dialog_fits_its_note(cx: &mut TestAppContext) {
    let (window, _, _) = shell_on("field-dialog-note", cx);
    let field = Field {
        ids: ["field-dialog-cancel", "field-dialog-save"],
        title: "Branch prefix".into(),
        note: "What each new branch starts with, before the name Koyo gives it, so your \
               branches sort together and anyone can tell them from everyone else's."
            .into(),
        placeholder: None,
        value: String::new(),
        secret: false,
        keeps: "Save",
        save: Box::new(|_, _| Ok(Kept::Closes)),
    };
    (cx.update_window(window, |_, window, cx| open(field, window, cx))).unwrap();
    cx.run_until_parked();
    let over = cx.read(modal::window).expect("the dialog");
    let cx = &mut VisualTestContext::from_window(over, cx);
    cx.run_until_parked();
    let height = cx.update(|window, _| window.bounds().size.height);
    let heading = cx.debug_bounds("field-dialog-heading").expect("the heading");
    let field = cx.debug_bounds("field-dialog-field").expect("the field");
    let buttons = cx.debug_bounds("dialog-footer").expect("the buttons");
    let padding = px(modal::PADDING);
    assert_eq!(heading.top(), padding, "the heading whole, at the padding");
    assert!(field.bottom() <= buttons.top(), "the field above the buttons: {field:?} {buttons:?}");
    assert_eq!(buttons.bottom(), height - padding, "the buttons at the padding");
}

/// A secret's field headed `title`, which takes only what starts with "ok", and keeping it does
/// what `kept` makes of it.
fn secret(title: &'static str, kept: impl Fn(String) -> Kept + 'static) -> Field {
    Field {
        ids: ["field-dialog-cancel", "field-dialog-keep"],
        title: title.into(),
        note: "Paste it.".into(),
        placeholder: None,
        value: String::new(),
        secret: true,
        keeps: "Keep",
        save: Box::new(move |typed, _| {
            if typed.starts_with("ok") {
                Ok(kept(typed.to_owned()))
            } else {
                Err("Not that.".into())
            }
        }),
    }
}

/// The sheet keeping a secret opens, carrying what was kept.
struct Carrying(String);

impl Render for Carrying {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn a_secret_kept_hands_what_it_started_to_the_sheet_it_opens_in_the_dialogs_place(
    cx: &mut TestAppContext,
) {
    let (window, _, _) = shell_on("field-dialog-opens", cx);
    let opened_over: Rc<RefCell<Option<AnyWindowHandle>>> = Rc::default();
    let over = Rc::clone(&opened_over);
    let field = secret("Secret", move |kept| {
        let over = Rc::clone(&over);
        Kept::Opens(Box::new(move |window, cx| {
            *over.borrow_mut() = Some(window.window_handle());
            modal::open(380., 170., window, cx, |_, _| Carrying(kept));
        }))
    });
    (cx.update_window(window, |_, window, cx| open(field, window, cx))).unwrap();
    cx.run_until_parked();
    let asking = cx.read(modal::window).expect("the dialog");
    let dialog = cx.read(modal::current::<FieldDialog>).expect("asking");
    let cx = &mut VisualTestContext::from_window(asking, cx);
    let shown = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            let dialog = dialog.read(cx);
            let masked = dialog.input.read(cx).presentation().is_masked();
            (dialog.field.title.to_string(), dialog.refused.clone(), masked)
        })
    };
    let typed_and_kept = |typed: &str, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.input.update(cx, |input, cx| input.set_value(typed.to_owned(), window, cx));
                dialog.save(window, cx);
            });
        });
        cx.run_until_parked();
    };
    assert_eq!(shown(cx), ("Secret".to_owned(), None, true));

    typed_and_kept("no", cx);
    assert_eq!(shown(cx), ("Secret".to_owned(), Some("Not that.".into()), true));
    assert!(opened_over.borrow().is_none(), "nothing opened");

    typed_and_kept(" ok-1 ", cx);
    assert!(cx.read(modal::current::<FieldDialog>).is_none(), "the dialog closed");
    let carried = cx.read(|cx| modal::current::<Carrying>(cx).map(|it| it.read(cx).0.clone()));
    assert_eq!(carried.as_deref(), Some("ok-1"), "the sheet in its place carries what was kept");
    assert_eq!(*opened_over.borrow(), Some(window), "over the window the dialog was over");
}
