//! A field dialog with a note of several lines: as high as its heading and note wrap to, the
//! field between the note and the buttons, the buttons at the padding.

use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, px};

use super::{Field, open};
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
        save: Box::new(|_, _| Ok(())),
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
