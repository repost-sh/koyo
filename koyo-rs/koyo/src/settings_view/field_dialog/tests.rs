//! A field dialog with a note of several lines: as high as its heading and note wrap to, the
//! field between the note and the buttons, the buttons at the padding. And one asking for two
//! secrets in turn: each shown as dots, a refusal said in place of the note, the second the one
//! the first's keeping gives, carrying it, and closing once what the second's keeping started is
//! done, which said first why it wasn't.

use futures::FutureExt as _;
use futures::channel::oneshot;
use gpui_kit::{AppContext as _, SharedString, TestAppContext, VisualTestContext, px};

use std::cell::RefCell;
use std::rc::Rc;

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

/// What keeping a value started, of what was kept, and where to say how it came out.
type Keeping = (String, oneshot::Sender<Result<(), SharedString>>);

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

#[gpui_kit::test]
fn a_dialog_of_two_secrets_asks_the_second_the_first_gives_and_waits_for_what_it_starts(
    cx: &mut TestAppContext,
) {
    let (window, _, _) = shell_on("field-dialog-two", cx);
    let keeping: Rc<RefCell<Vec<Keeping>>> = Rc::default();
    let started = Rc::clone(&keeping);
    let first = secret("First", move |first| {
        let started = Rc::clone(&started);
        Kept::Next(secret("Second", move |second| {
            let (done, kept) = oneshot::channel();
            started.borrow_mut().push((format!("{first} {second}"), done));
            Kept::Once(kept.map(Result::unwrap).boxed_local())
        }))
    });
    (cx.update_window(window, |_, window, cx| open(first, window, cx))).unwrap();
    cx.run_until_parked();
    let over = cx.read(modal::window).expect("the dialog");
    let dialog = cx.read(modal::current::<FieldDialog>).expect("asking");
    let cx = &mut VisualTestContext::from_window(over, cx);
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
    assert_eq!(shown(cx), ("First".to_owned(), None, true));

    typed_and_kept("no", cx);
    assert_eq!(shown(cx), ("First".to_owned(), Some("Not that.".into()), true));

    typed_and_kept(" ok-1 ", cx);
    assert_eq!(shown(cx), ("Second".to_owned(), None, true));
    let value = cx.read(|cx| dialog.read(cx).input.read(cx).value().to_string());
    assert_eq!(value, "", "the second asked for with an empty field");

    typed_and_kept("ok-2", cx);
    let (kept, done) = keeping.borrow_mut().pop().expect("keeping started");
    assert_eq!(kept, "ok-1 ok-2", "the second carries the first");
    assert!(cx.read(|cx| dialog.read(cx).keeping), "waiting for it");
    done.send(Err("It didn't happen.".into())).unwrap();
    cx.run_until_parked();
    assert_eq!(shown(cx), ("Second".to_owned(), Some("It didn't happen.".into()), true));

    typed_and_kept("ok-3", cx);
    let (_, done) = keeping.borrow_mut().pop().expect("keeping started again");
    done.send(Ok(())).unwrap();
    cx.run_until_parked();
    assert!(cx.read(modal::current::<FieldDialog>).is_none(), "closed once it's done");
}
