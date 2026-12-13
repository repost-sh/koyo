//! A device's tab kept with the window: by its device, the picker's not at all, and brought
//! back starting nothing until it's asked to.

use gpui_kit::TestAppContext;

use super::{file, launch, main_with, tabs_of, titles, written};
use crate::shell::kept::{Kept, KeptPane, KeptTree};
use crate::test_support::{draw, iphone, repo, select, shell_with};

#[gpui_kit::test]
fn a_device_s_tab_is_kept_by_its_device_and_the_picker_s_isnt(cx: &mut TestAppContext) {
    let root = repo("kept-window-device", &[("README.md", "hi\n")]);
    let path = file("kept-window-device-file", &Kept::default());
    let (window, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);
    select(&shell, &root, cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.device_pane(shell.win, Some(iphone("UDID-K")), true, cx)
        });
        shell.shared.update(cx, |shared, cx| {
            shared.device_pane(shell.win, None, true, cx)
        });
    });
    let device = KeptTree::Pane(KeptPane::Device {
        udid: "UDID-K".into(),
        name: "iPhone 17 Pro".into(),
        ipad: false,
        phone: false,
    });
    assert_eq!(written(&path, cx), main_with(&root, 0, &[device]));
    draw(window, cx);
}

/// QU7: a device's tab brought back starts nothing, a simulator being gigabytes; its Start
/// starts it (here, with no host under test, the start is tried and fails).
#[gpui_kit::test]
fn a_device_s_tab_brought_back_starts_nothing_until_asked(cx: &mut TestAppContext) {
    let root = repo("kept-window-device-back", &[("README.md", "hi\n")]);
    let device = KeptTree::Pane(KeptPane::Device {
        udid: "UDID-BACK".into(),
        name: "iPhone 17 Pro".into(),
        ipad: false,
        phone: false,
    });
    let path = file(
        "kept-window-device-back-file",
        &main_with(&root, 0, &[device]),
    );
    let (window, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);
    select(&shell, &root, cx);
    assert_eq!(
        tabs_of(&shell, &root, cx),
        (titles(&[&["iPhone 17 Pro"]]), 0)
    );
    let view = cx
        .read(|cx| (shell.read(cx).shared.read(cx)).shown_device_view(shell.read(cx).win, cx))
        .expect("the device's tab");
    let link = cx
        .read(|cx| view.read(cx).link().cloned())
        .expect("its link");
    assert_eq!(
        cx.read(|cx| link.read(cx).state.clone()),
        crate::devices::State::Off
    );
    (gpui_kit::AppContext::update_window(cx, window, |_, window, cx| {
        view.update(cx, |view, cx| view.start_asking(window, cx));
    }))
    .expect("the window");
    let state = cx.read(|cx| link.read(cx).state.clone());
    assert!(
        matches!(state, crate::devices::State::Failed(_)),
        "{state:?}"
    );
}
