//! Action bindings that update [`Settings`](super::Settings) directly from menus and controls.

use gpui_kit::App;

use super::{
    FlipDetailsItem, SetAccountsThreshold, SetBranchPrefix, SetChatActivity, SetChatMode,
    SetChatTextSize, SetChatVerbosity, SetChatWidth, SetLanguageServer, SetLoosePages,
    SetMostLanguageServers, SetPreviewFiles, SetSaveScope, chat_cli, chat_provider, placement,
    update,
};

pub(super) fn init(cx: &mut App) {
    placement::init(cx);
    chat_provider::init(cx);
    chat_cli::init(cx);
    cx.on_action(|SetPreviewFiles(on): &SetPreviewFiles, cx| {
        update(cx, |settings| settings.preview_files = *on);
    });
    cx.on_action(
        |SetAccountsThreshold(threshold): &SetAccountsThreshold, cx| {
            update(cx, |settings| settings.accounts.threshold = *threshold);
        },
    );
    cx.on_action(|SetSaveScope(scope): &SetSaveScope, cx| {
        update(cx, |settings| settings.save_scope = *scope);
    });
    cx.on_action(|SetLoosePages(pages): &SetLoosePages, cx| {
        update(cx, |settings| settings.loose_pages = *pages);
    });
    cx.on_action(
        |SetMostLanguageServers(most): &SetMostLanguageServers, cx| {
            update(cx, |settings| settings.most_language_servers = *most);
        },
    );
    cx.on_action(
        |SetLanguageServer { name, scope, on }: &SetLanguageServer, cx| {
            update(cx, |settings| settings.set_server(name, scope, *on));
        },
    );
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
