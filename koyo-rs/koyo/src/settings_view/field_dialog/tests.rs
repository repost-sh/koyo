//! The token for hosts' dialog: as high as its heading and note wrap to, the field between the
//! note and the buttons, the buttons at the padding, and the token shown as dots.

use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, px};

use super::{Field, FieldDialog, open};
use crate::accounts::words;
use crate::modal;
use crate::test_support::shell_on;

#[gpui_kit::test]
fn the_token_dialog_fits_its_note_and_shows_the_token_as_dots(cx: &mut TestAppContext) {
    let (window, _, _) = shell_on("field-dialog-token", cx);
    let field = Field {
        ids: ["field-dialog-cancel", "field-dialog-save"],
        title: "Token for hosts",
        note: words::token_note("someone@example.com", true).into(),
        placeholder: Some("sk-ant-oat01-…"),
        value: "sk-ant-oat01-secret".into(),
        secret: true,
        save: Box::new(|_, _| Ok(())),
    };
    (cx.update_window(window, |_, window, cx| open(field, window, cx))).unwrap();
    cx.run_until_parked();
    let (over, dialog) = cx
        .read(|cx| Some((modal::window(cx)?, modal::current::<FieldDialog>(cx)?)))
        .expect("the dialog");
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
    let masked = cx.read(|cx| dialog.read(cx).input.read(cx).presentation().is_masked());
    assert!(masked, "the token shows as dots");
}
