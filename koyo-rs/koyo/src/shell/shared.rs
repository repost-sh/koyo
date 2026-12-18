//! What the app's windows share: the projects, their worktrees and their tabs (`Workspace`), and
//! what runs behind the panes: the terminals, the chats, the launchers, and the window as it's
//! kept for the next launch. Each window's `Shell` draws it and keeps only what's the window's
//! own; a change to it is told to every shell, which draws again. What follows from the data
//! alone follows each change here, whichever window made it: what's gone is let go of, and the
//! window's file is written a moment later. What the hosts say comes here too: each host's
//! projects and their worktrees as it follows them (`projects/listing.rs`), the Environment panel
//! of each worktree in Cloud setting its project's environment up (`crate::right_panel`), and
//! what waits on a new worktree's container to run (`containers`).

use std::collections::HashMap;

use gpui_kit::component::Theme;
use gpui_kit::{Context, Subscription, Task};

use super::{HeldCheckouts, KeptWindow, containers, gone, routed};
use crate::chat::ChatTabs;
use crate::model::{Pane, Workspace};
use crate::place::{HostId, WorktreeId};
use crate::right_panel::Environments;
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
    /// The Environment panel of each worktree in Cloud setting its project's environment up, and
    /// whether it's open (`crate::right_panel`).
    pub environments: Environments,
    /// Each host's projects as the app follows them (`projects/listing.rs`).
    pub(crate) projects_followed: HashMap<HostId, Task<()>>,
    /// The new worktrees in Cloud, each with what's done on it once its container runs: its
    /// chat opened, or told what to do (`containers`).
    pub(super) chats_once_running: Vec<(WorktreeId, containers::Opening)>,
    /// The windows open, each with its shell (`routed.rs`).
    pub(super) windows: routed::Windows,
    /// What the walks that let go of the checkouts, tabs and panes gone went by when they last
    /// ran (`gone`).
    pub(super) let_go_at: gone::Keys,
    _subscriptions: [Subscription; 5],
}

impl Shared {
    /// The app's projects and what runs behind their panes, brought back as `kept` has them:
    /// each project on the hosts that held it, with its worktrees and their tabs, and the pages
    /// that are no checkout's, at once; then each host's projects as it lists them, followed from
    /// now on.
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
            cx.observe_global::<crate::hosts::Hosts>(Self::follow_hosts),
            Self::hear_windows_close(cx),
        ];
        let mut shared = Shared {
            workspace: Workspace::default(),
            terminals: crate::terminals::Terminals::default(),
            chat_tabs,
            launchers: crate::launcher::Panes::default(),
            kept,
            checkouts: HeldCheckouts::default(),
            environments: Environments::default(),
            projects_followed: HashMap::new(),
            chats_once_running: Vec::new(),
            windows: routed::Windows::default(),
            let_go_at: gone::Keys::default(),
            _subscriptions,
        };
        shared.restore_window(cx);
        shared.follow_hosts(cx);
        shared.restore_pages(cx);
        shared.show_space(settings::get(cx).space, cx);
        shared.follow_projects(cx);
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
