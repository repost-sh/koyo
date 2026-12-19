//! The window's actions: those the shell answers itself, their keys, and the handlers on
//! the window's root that hear them wherever the keyboard is.

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, App, Context, Div, InteractiveElement as _, KeyBinding, KeyContext,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, NavigationDirection, ParentElement as _,
    Subscription, Window, actions,
};

use super::layout_menus::layout_items;
use super::{Shared, Shell, shown_page, spaces, splitting, switcher, with_menu};
use crate::model::NewPane;
use crate::model::SettingsTab;
use crate::navigation::{CloseSettings, GoBack, GoForward};
use crate::place::WorktreeId;
use crate::projects::{self, NewWorktree};
use crate::settings_view::{
    self, EditBranchPrefix, EditPagesOpenAt, RemoveAccount, ReplaceAccountToken, ShowPage,
};
use crate::{browser, picker, terminals};

actions!(
    koyo,
    [
        ToggleSidebar,
        ToggleBottomPanel,
        NewChat,
        NewTerminal,
        StopTerminal,
        ReopenClosedTab,
        CloseTab,
        SwitchTab,
        SwitchTabBack,
        EditTheme,
        /// Minimizes the window to the Dock. No key: ⌘M would be a key the window has never
        /// taken, and isn't bound until it's been seen on screen.
        Minimize,
        /// Zooms the window, or back. No key, as macOS gives none.
        Zoom
    ]
);

/// Opens a terminal in a tab of its own on this worktree, the worktree selected first: what its
/// header's + in the sidebar offers.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = koyo, no_json)]
pub struct NewTerminalIn(pub WorktreeId);

/// Opens a new chat in a tab of its own on this worktree, the worktree selected first: what its
/// header's + in the sidebar offers.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = koyo, no_json)]
pub struct NewChatIn(pub WorktreeId);

/// Opens a new page in a tab of its own on this worktree, the worktree selected first: what its
/// header's + in the sidebar offers.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = koyo, no_json)]
pub struct NewBrowserIn(pub WorktreeId);

/// Shows this worktree's Editor, the worktree selected first: what its header's + in the sidebar
/// offers.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = koyo, no_json)]
pub struct NewEditorIn(pub WorktreeId);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-b", ToggleSidebar, None),
        KeyBinding::new("cmd-j", ToggleBottomPanel, None),
        KeyBinding::new("cmd-shift-t", ReopenClosedTab, None),
        KeyBinding::new("alt-cmd-l", browser::ToggleDownloads, None),
        KeyBinding::new("cmd-n", NewWorktree, None),
        KeyBinding::new("cmd-w", CloseTab, None),
        KeyBinding::new("ctrl-tab", SwitchTab, None),
        KeyBinding::new("ctrl-shift-tab", SwitchTabBack, None),
    ]);
    splitting::bind_keys(cx);
}

impl Shell {
    /// Escape in `window`, this shell's, while something's in hand, lets go of it as though it
    /// was never taken up ([`Shell::put_back`]), before anything else hears the key.
    pub(super) fn hear_escape(window: &Window, cx: &mut Context<Self>) -> Subscription {
        let (me, mine) = (cx.weak_entity(), window.window_handle());
        cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key != "escape" || window.window_handle() != mine {
                return;
            }
            if me
                .update(cx, |shell, cx| shell.put_back(window, cx))
                .unwrap_or(false)
            {
                cx.stop_propagation();
            }
        })
    }

    /// Lets go of what's in hand in `window` as though it was never taken up: nothing moves,
    /// splits or is torn off, its row slides back into its place, and its card goes. Whether
    /// anything was in hand.
    fn put_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !cx.stop_active_drag(window) {
            return false;
        }
        for hand in [&self.tab_hand, &self.row_hand, &self.mark_hand] {
            hand.let_go();
        }
        self.pinned_hand.let_go();
        super::flight::card::put_down(cx);
        cx.notify();
        true
    }
}

impl Shell {
    /// The key context of the window's root: the settings' while the Settings tab is shown, else
    /// the spaces' (`spaces::bind_keys`).
    pub(super) fn root_keys(settings: bool) -> KeyContext {
        let mut keys = KeyContext::default();
        keys.add(if settings { "Settings" } else { spaces::SPACES });
        keys
    }

    /// What the window does with its actions, presses and drags, wherever they land.
    pub(super) fn handle_actions(root: Div, cx: &mut Context<Self>) -> Div {
        Self::handle_settings(root, cx)
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(
                cx.listener(|this, _: &browser::ToggleDownloads, window, cx| {
                    browser::DownloadsButton::toggle(&this.downloads, window, cx);
                }),
            )
            .map(|root| Self::handle_go_to_file(root, cx))
            .map(|root| Self::handle_links(root, cx))
            .map(|root| Self::handle_editor(root, cx))
            .map(|root| Self::handle_environment(root, cx))
            .map(|root| Self::handle_splitting(root, cx))
            .on_action(cx.listener(Self::toggle_bottom_panel))
            .on_action(cx.listener(|this, _: &NewChat, _, cx| this.new_tab(NewPane::Chat, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                if (this.shared.read(cx).workspace)
                    .settings_shown(this.win)
                    .is_some()
                {
                    this.shared.update(cx, Shared::close_settings);
                } else if !this.close_apart_shown(window, cx) {
                    this.close_current(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SwitchTab, window, cx| {
                switcher::switch(this, cx.entity(), 1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTabBack, window, cx| {
                switcher::switch(this, cx.entity(), -1, window, cx);
            }))
            .on_modifiers_changed(|event: &ModifiersChangedEvent, _, cx| {
                if !event.modifiers.control {
                    switcher::released(cx);
                }
            })
            .on_action(
                cx.listener(|this, _: &NewTerminal, _, cx| this.new_tab(NewPane::Terminal, cx)),
            )
            .on_action(cx.listener(|this, _: &StopTerminal, window, cx| {
                this.stop_shown_terminal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ReopenClosedTab, window, cx| {
                this.reopen_closed_tab(window, cx);
            }))
            .on_action(|_: &Minimize, window, _| window.minimize_window())
            .on_action(|_: &Zoom, window, _| window.zoom_window())
            .map(|root| Self::handle_launcher(root, cx))
            .map(|root| Self::handle_new_in(root, cx))
            .map(|root| projects::handle_actions(root, cx))
            .map(|root| super::moves::handle_actions(root, cx))
            .map(|root| super::containers::handle_actions(root, cx))
            .map(|root| spaces::handle_actions(root, cx))
            .map(|root| shown_page::handle_actions(root, cx))
            .map(|root| Self::handle_pinned(root, cx))
            .map(|root| crate::chat::heard_at_window(root, cx))
            .map(browser::handle_actions)
            .map(|root| terminals::handle_actions(root, cx))
            .on_action(|_: &EditBranchPrefix, window, cx| {
                settings_view::edit_branch_prefix(window, cx);
            })
            .on_action(|_: &EditPagesOpenAt, window, cx| {
                settings_view::edit_pages_open_at(window, cx);
            })
            .on_action(|ReplaceAccountToken(email): &ReplaceAccountToken, window, cx| {
                settings_view::replace_token(email, window, cx);
            })
            .on_action(|RemoveAccount(email): &RemoveAccount, window, cx| {
                crate::accounts::ask_remove(email.clone(), window, cx);
            })
            .on_drag_move(cx.listener(Self::resize_sidebar))
            .on_drag_move(cx.listener(Self::resize_chat_details))
            .child(Self::hearing_let_go(cx))
            .child(crate::popup::listener())
            .on_action(cx.listener(|this, _: &EditTheme, window, cx| {
                picker::open(this.right_clicked_at, window, cx);
            }))
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                if event.button == MouseButton::Right {
                    this.right_clicked_at = event.position;
                }
            }))
            .map(|root| with_menu(root, |_, cx| layout_items(NativeMenu::new(), cx)))
    }
}

impl Shell {
    /// What the window does with a new terminal, chat or page, or the Editor, asked for on a
    /// worktree of its own.
    fn handle_new_in(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, NewTerminalIn(at): &NewTerminalIn, _, cx| {
            this.new_tab_in(at, NewPane::Terminal, cx);
        }))
        .on_action(cx.listener(|this, NewChatIn(at): &NewChatIn, _, cx| {
            this.new_tab_in(at, NewPane::Chat, cx);
        }))
        .on_action(cx.listener(|this, NewBrowserIn(at): &NewBrowserIn, _, cx| {
            this.new_tab_in(at, NewPane::Browser, cx);
        }))
        .on_action(cx.listener(|this, NewEditorIn(at): &NewEditorIn, window, cx| {
            if this.select_worktree(at, cx) {
                this.show_editor(window, cx);
            }
        }))
    }

    /// Opens a new tab of `kind` on the worktree `at`, selecting it for the tab: nothing once
    /// it's gone.
    fn new_tab_in(&mut self, at: &WorktreeId, kind: NewPane, cx: &mut Context<Self>) {
        if self.select_worktree(at, cx) {
            self.new_tab(kind, cx);
        }
    }

    /// Selects the worktree `at` in this window; whether it's still there to select.
    fn select_worktree(&mut self, at: &WorktreeId, cx: &mut Context<Self>) -> bool {
        let by = self.win;
        self.shared.update(cx, |shared, _| {
            let Some((project, branch)) = shared.workspace.unit_of(at) else {
                return false;
            };
            shared.workspace.select_branch(by, project, branch);
            true
        })
    }

    /// What the window does with the Settings tab's actions, and with the mouse's back and
    /// forward buttons, which step the Settings tab the window shows.
    fn handle_settings(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, ShowPage(page), _, cx| {
            this.step_settings(|tab| tab.go(*page), cx);
        }))
        .on_action(cx.listener(Self::open_settings))
        .on_action(cx.listener(|this, _: &CloseSettings, _, cx| {
            this.shared.update(cx, Shared::close_settings);
        }))
        .on_action(cx.listener(|this, _: &GoBack, _, cx| {
            this.step_settings(SettingsTab::back, cx);
        }))
        .on_action(cx.listener(|this, _: &GoForward, _, cx| {
            this.step_settings(SettingsTab::forward, cx);
        }))
        .on_mouse_down(
            MouseButton::Navigate(NavigationDirection::Back),
            cx.listener(|this, _, _, cx| this.step_settings(SettingsTab::back, cx)),
        )
        .on_mouse_down(
            MouseButton::Navigate(NavigationDirection::Forward),
            cx.listener(|this, _, _, cx| this.step_settings(SettingsTab::forward, cx)),
        )
    }

    /// Steps the Settings tab the window shows, as `step` says.
    fn step_settings(
        &mut self,
        step: impl FnOnce(&mut SettingsTab) -> bool,
        cx: &mut Context<Self>,
    ) {
        let by = self.win;
        (self.shared).update(cx, |shared, cx| shared.step_settings(by, step, cx));
    }

    /// Has `window`'s red button ask about what closing it would lose. No key closes the window:
    /// ⌘W closes what's shown in it, and the dock icon opens it again once closed.
    pub(super) fn guard_closing(window: &Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let closes = shell.update(cx, |shell, cx| {
                if !shell.shared.read(cx).others_open(shell.win) {
                    shell.ask_to_close(window, cx);
                    return false;
                }
                shell.give_back(cx);
                true
            });
            closes.unwrap_or(true)
        });
    }

    /// Closes the window, the last one open, once the person may leave its pages, the Editors'
    /// among them, which close with it; asked already, it waits for the answers. A window torn
    /// off gives the main window back what it held as it goes. Another window open, a window
    /// closes at once: everything goes on in the app, the main window's tabs coming back as it
    /// opens again.
    pub(super) fn ask_to_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (closing, me) = (window.window_handle(), cx.weak_entity());
        let close = move |cx: &mut App| {
            let _ = me.update(cx, |shell, cx| shell.give_back(cx));
            (closing.update(cx, |_, window, _| window.remove_window())).ok();
        };
        self.ask_all_then(close, cx);
    }

    /// Does `then` once the person may leave every page, the Editors' among them.
    pub(crate) fn ask_all_then(
        &mut self,
        then: impl FnOnce(&mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let pages = self.shared.read(cx).pages_of(|_| true, cx);
        let then = move |_: &mut Self, cx: &mut Context<Self>| cx.defer(then);
        self.ask_pages_then(pages, then, cx);
    }
}
