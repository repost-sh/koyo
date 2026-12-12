//! Action bindings that update [`Settings`](super::Settings) directly from menus and controls.

use gpui_kit::App;

use super::{
    FlipDetailsItem, SetAccountsThreshold, SetBranchPrefix, SetChatActivity, SetChatMode,
    SetChatTextSize, SetChatVerbosity, SetChatWidth, SetLoosePages, chat_cli, chat_provider,
    placement, update,
};

pub(super) fn init(cx: &mut App) {
    placement::init(cx);
    chat_provider::init(cx);
    chat_cli::init(cx);
    cx.on_action(
        |SetAccountsThreshold(threshold): &SetAccountsThreshold, cx| {
            update(cx, |settings| settings.accounts.threshold = *threshold);
        },
    );
    cx.on_action(|SetLoosePages(pages): &SetLoosePages, cx| {
        update(cx, |settings| settings.loose_pages = *pages);
    });
    cx.on_action(|SetChatVerbosity(verbosity): &SetChatVerbosity, cx| {
        update(cx, |settings| settings.chat_verbosity = *verbosity);
    });
    cx.on_action(|SetChatWidth(width): &SetChatWidth, cx| {
        update(cx, |settings| settings.chat_width = *width);
    });
    cx.on_action(|SetChatActivity(activity): &SetChatActivity, cx| {
        update(cx, |settings| settings.chat_activity = *activity);
    });
    cx.on_action(|SetChatTextSize(size): &SetChatTextSize, cx| {
        update(cx, |settings| settings.fonts.chat_size = *size);
    });
    cx.on_action(|SetChatMode(mode): &SetChatMode, cx| {
        update(cx, |settings| settings.chat_mode = *mode);
    });
    cx.on_action(|FlipDetailsItem(item): &FlipDetailsItem, cx| {
        update(cx, |settings| settings.chat_details.flip(*item));
    });
    cx.on_action(|SetBranchPrefix(prefix): &SetBranchPrefix, cx| {
        update(cx, |settings| settings.branch_prefix = prefix.clone());
    });
}
