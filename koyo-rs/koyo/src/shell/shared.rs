//! What the app's windows share: the projects, their worktrees and their tabs (`Workspace`), and
//! what runs behind the panes: the terminals, the chats, the launchers, and the window as it's
//! kept for the next launch. Each window's `Shell` draws it and keeps only what's the window's
//! own; a change to it is told to every shell, which draws again. What follows from the data
//! alone follows each change here, whichever window made it: what's gone is let go of, and the
//! window's file is written a moment later.

use gpui_kit::component::Theme;
use gpui_kit::{Context, Subscription};

use super::{HeldCheckouts, KeptWindow, gone, routed};
use crate::chat::ChatTabs;
use crate::model::{Pane, Workspace};
use crate::settings;

pub struct Shared {
    pub workspace: Workspace,
    /// The terminals the tabs show.
    pub terminals: crate::terminals::Terminals,
    /// The chats the tabs show.
    pub chat_tabs: ChatTabs,
    /// The launchers of the launcher panes (`crate::launcher::Panes`).
    pub(crate) launchers: crate::launcher::Panes,
    /// The window as it is, kept for the next one.
    pub kept: KeptWindow,
    /// The checkouts of the worktrees in the sidebar a window has selected (`held_checkouts.rs`).
    pub checkouts: HeldCheckouts,
    /// The windows open, each with its shell (`routed.rs`).
    pub(super) windows: routed::Windows,
    /// What the walks that let go of the checkouts, tabs and panes gone went by when they last
    /// ran (`gone`).
    pub(super) let_go_at: gone::Keys,
    _subscriptions: [Subscription; 4],
}

impl Shared {
    /// The app's projects and what runs behind their panes, brought back as `kept` has them:
    /// the pages that are no checkout's at once, each checkout's tabs as git lists it.
    pub fn new(kept: KeptWindow, cx: &mut Context<Self>) -> Self {
        let chat_tabs = ChatTabs::new(cx);
        Self::keep_on_the_way_out(cx);
        let _subscriptions = [
            cx.observe_self(|this, cx| {
                this.close_windows_holding_nothing(cx);
                this.let_go_of_what_is_gone(cx);
                this.keep_window(cx);
            }),
            settings::on_change(cx, Self::settings_changed),
            cx.observe_global::<Theme>(|this, cx| this.terminals.tell_theme(cx)),
            Self::hear_windows_close(cx),
        ];
        let mut shared = Shared {
            workspace: Workspace::new(&settings::get(cx).projects),
            terminals: crate::terminals::Terminals::default(),
            chat_tabs,
            launchers: crate::launcher::Panes::default(),
            kept,
            checkouts: HeldCheckouts::default(),
            windows: routed::Windows::default(),
            let_go_at: gone::Keys::default(),
            _subscriptions,
        };
        shared.restore_pages(cx);
        shared.show_space(settings::get(cx).space, cx);
        shared.reload_projects(cx);
        shared.terminals.tell_theme(cx);
        shared
    }
}

impl Shared {
    /// The settings changed: every terminal's program follows the app's theme, its tab shown or
    /// not, and the loose pages are those of the space shown. A pinned or a loose page shown
    /// stays shown wherever the tabs list it.
    fn settings_changed(&mut self, cx: &mut Context<Self>) {
        self.terminals.tell_theme(cx);
        self.follow_space_pages(cx);
    }

    /// A pane for a new chat on the person's provider, where they have its chats run: in
    /// Koyo's chat view, or in the provider's own CLI.
    pub(crate) fn chat_pane(&mut self, cx: &mut Context<Self>) -> Pane {
        let settings = settings::get(cx);
        let provider = settings.default_chat_provider.clone();
        match settings.new_chats_run_in() {
            settings::Harness::Koyo => Pane::new_chat(&provider),
            settings::Harness::Cli => self.cli_chat_pane(&provider, cx),
        }
    }
}
