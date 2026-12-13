//! The window (`docs/layout.md`): translucent rails around the sidebar on the glass and the
//! islands beside it, folded away with the sidebar in compact mode (`rails`). The sidebar slot
//! holds the sidebar, and the islands the tab shown: a checkout's, a pinned or a loose page's, or
//! the Settings tab's pages (`settings_tab`); right of a checkout's tab that holds a chat, the
//! chat's details in a sidebar of their own (`chat_details`).

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::Theme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Div, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, Point, Render, ScrollHandle,
    Styled, Subscription, Task, Window, div, px,
};

use crate::chat::ChatTabs;
use crate::model::{Front, NewPane, Pane, PaneKind, SettingsTab, Tab, Workspace};
use crate::navigation::{OpenSettings, SettingsPage};
use crate::right_panel::RightPanel;
use crate::place::{HostId, WorktreeId};
use crate::settings;
use crate::settings_view::{self, PageList};
use crate::theme::Palette;
use crate::theme::card::island;
use crate::{backdrop, bottom, chat_backdrop, gradient, keyboard, theme};

mod actions;
mod browser_tabs;
#[cfg(test)]
mod budget;
pub mod checklist;
mod chat_details;
mod closing;
pub(crate) mod containers;
mod device_tabs;
mod edges;
mod editor_buttons;
mod editor_tab;
mod elements;
mod entering;
mod file_rows;
mod gone;
mod held_checkouts;
mod into_focus;
pub(crate) mod kept;
mod keys;
mod layout_menus;
mod leaving;
mod loose;
pub(crate) mod moves;
mod one_tab;
mod pane_header;
mod pictures;
mod pinned;
mod rails;
mod reopen;
mod reorder;
mod settings_tab;
mod shown_page;
pub mod sidebar;
mod sight;
pub mod spaces;
mod splits;
mod splitting;
mod state;
mod switcher;
mod tab_face;
mod tab_list;
mod tile_grid;
mod top_rail;
mod unmade;
mod update_prompt;
mod visits;

pub use actions::{
    CloseTab, EditTheme, Minimize, NewChat, NewTerminal, ReopenClosedTab, SwitchTab,
    ToggleBottomPanel, ToggleSidebar, Zoom, init,
};
#[cfg(feature = "visual-check")]
pub use actions::StopTerminal;
pub use splitting::{SplitDown, SplitRight};
#[cfg(all(target_os = "macos", feature = "visual-check"))]
pub use switcher::visual::run as check_switcher;
use elements::drag_area;
use sidebar::{SidebarFrame, slide_out};
pub use elements::{
    NEW_PAGE, action_button, add_project_row, cut_to_fit, glass, icon, icon_button,
    new_page_button, noted, new_tab_button, project_error, resize_handle, row, row_shape,
    section_label, selectable, solid, tab_close_button, text_button,
};
pub use file_rows::{ROW, file_icon, file_label, file_name, file_row, relative};
pub use held_checkouts::HeldCheckouts;
pub use kept::{KeptWindow, reopen};
pub(crate) use closing::{ToAsk, confirm};
pub use layout_menus::{address_bar_menu, sidebar_menu, tab_area, with_menu};
pub use loose::{loose_close, loose_list, loose_row, loose_spot, takes_tabs};
pub(crate) use one_tab::Place;
pub use settings_tab::{settings_close, settings_row};
pub use reorder::{InHand, List, MOTION, Reorder, TabHand, key_of, on_move};
pub use splits::{Dragged, DraggedPane, drag_chip};
pub use tab_face::Face;
pub use pinned::{CopyToWorktree, hides_pinned_zone, pinned_picture, pinned_zone_says};
#[cfg(test)]
pub use pinned::{ClosePinned, PinnedMenu, RemovePinned, RepinAtCurrent, Unpin};
pub use tab_list::{tab_list, tab_row, title_with_end};
pub use tile_grid::{Arrange, Landing, TileGrid, TileHand};

pub struct Shell {
    pub workspace: Workspace,
    /// What the Settings tab's list of pages keeps while the tab's closed.
    settings_pages: Entity<PageList>,
    /// Closed, the window is in compact mode: the rails fold away with the sidebar.
    sidebar_open: bool,
    /// The sidebar's width while its edge is dragged, before it's saved.
    sidebar_dragged: Option<f32>,
    /// The right sidebar's width while its edge is dragged, before it's saved (`chat_details`).
    chat_details_dragged: Option<f32>,
    /// The checkouts of the worktrees in the sidebar that have been selected.
    pub checkouts: HeldCheckouts,
    /// The Environment panel of each worktree in Cloud setting its project's environment up.
    pub right_panel: RightPanel,
    bottom_panel_open: bool,
    /// The terminals the tabs show.
    pub terminals: crate::terminals::Terminals,
    /// The chats the tabs show.
    pub chat_tabs: ChatTabs,
    /// The launchers of the launcher panes (`crate::launcher::Panes`).
    pub(crate) launchers: crate::launcher::Panes,
    /// The window as it is, kept for the next one.
    pub kept: KeptWindow,
    /// Where the sidebar's space is as two fingers move it between spaces, or the spring
    /// settles it.
    pub swipe: spaces::Swipe,
    /// How far the sidebar's rows are scrolled.
    pub(crate) sidebar_scroll: ScrollHandle,
    pub focus: FocusHandle,
    /// What's still to happen to the keyboard, which only the person moves (`keys`).
    keys: keys::Handing,
    /// Where the window was last right-clicked, for the theme picker the sidebar's and the top
    /// rail's menus open (`layout_menus`).
    pub(crate) right_clicked_at: Point<Pixels>,
    /// The tile or space mark in the sidebar under the pointer, and its card.
    pub(crate) sidebar_hover: sidebar::Hover,
    /// The sidebar's controls and address bar for the page shown.
    pub(crate) sidebar_top: sidebar::Top,
    /// The top bar's downloads button, beside the sidebar's toggle.
    downloads: Entity<crate::browser::DownloadsButton>,
    /// Draws the shell again as the update moves (`update_prompt`).
    _updates: Option<Subscription>,
    /// The tab being dragged along its list, shared by every list of tabs.
    pub tab_hand: Rc<TabHand>,
    /// The row being dragged along its list in the sidebar: a worktree among its project's, or a
    /// project among the space's.
    pub row_hand: Rc<TabHand>,
    /// The space's mark being dragged along the sidebar's foot.
    pub mark_hand: Rc<TabHand>,
    /// The pinned page's tile being dragged about its own grid, at the sidebar's head or on the
    /// top rail, and a page from elsewhere landing among them.
    pub pinned_hand: Rc<TileHand>,
    /// What the walks that let go of what's gone went by when they last ran (`gone`).
    let_go_at: gone::Keys,
    /// Each host's projects as the window follows them (`projects/listing.rs`).
    pub(crate) projects_followed: HashMap<HostId, Task<()>>,
    /// What each move asked of from a worktree's menu would do, as its host answered (`moves`).
    pub(crate) moves: Entity<moves::Asks>,
    /// The new worktrees in Cloud, each with what's done on it once its container runs: its
    /// chat opened, or told what to do (`containers`).
    chats_once_running: Vec<(WorktreeId, containers::Opening)>,
    /// The next tick of the time a step of a container's making has taken, on its row.
    making_ticks: Option<Task<()>>,
    _subscriptions: [Subscription; 14],
}

impl Shell {
    pub fn new(window: &mut Window, kept: KeptWindow, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let settings_pages = cx.new(|cx| PageList::new(window, cx));
        let chat_tabs = ChatTabs::new(cx);
        Self::keep_on_the_way_out(cx);
        let downloads = cx.new(crate::browser::DownloadsButton::new);
        let _subscriptions = [
            settings::observe(cx),
            cx.observe_window_bounds(window, |_, window, cx| {
                crate::browser::fullscreen::window_resized(window, cx);
            }),
            cx.observe(&settings_pages, |_, _, cx| cx.notify()),
            cx.observe_window_visibility(window, |this, visibility, window, cx| {
                this.tell_sight(window, cx);
                if visibility.is_visible() {
                    window.refresh();
                    chat_backdrop::look_again(cx);
                }
            }),
            cx.observe_window_activation(window, |_, window, cx| {
                keyboard::follow_focus(window, cx);
                keyboard::key_state(window);
                if window.is_window_active() {
                    crate::accounts::window_activated(cx);
                }
            }),
            cx.observe_in(&cx.entity(), window, |this, _, window, cx| {
                this.workspace.stamp_shown();
                this.follow_space(cx);
                this.let_go_of_what_is_gone(cx);
                this.follow_selection(window, cx);
                this.make_shown(window, cx);
                this.keep_window(cx);
                this.tell_sidebar_top(cx);
                let pane = (this.workspace.tab_shown()).map(|tab| tab.first().id);
                let settings = this.workspace.settings_shown().map(SettingsTab::page);
                let showing = (settings, this.sidebar_open, pane);
                crate::popup::showing(window.window_handle(), &showing, cx);
            }),
            cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx)),
            cx.on_focus_in(&focus, window, |_, window, cx| keyboard::follow_focus(window, cx)),
            settings::observe_in(window, cx, Self::settings_changed),
            cx.observe_global::<Theme>(|this, cx| this.terminals.tell_theme(cx)),
            cx.observe_global::<crate::hosts::Hosts>(Self::follow_hosts),
            crate::browser::profiles::on_change(cx, |this, cx| {
                if this.shows(SettingsPage::Browser) {
                    cx.notify();
                }
            }),
            cx.subscribe(&downloads, |_, _, _: &crate::browser::CameOrWent, cx| cx.notify()),
            crate::workspace_service::observe(cx),
        ];
        Self::guard_closing(window, cx);
        let mut shell = Shell {
            workspace: Workspace::default(),
            settings_pages,
            sidebar_open: settings::get(cx).sidebar_open_on_launch,
            sidebar_dragged: None,
            chat_details_dragged: None,
            checkouts: HeldCheckouts::default(),
            right_panel: RightPanel::default(),
            bottom_panel_open: false,
            terminals: crate::terminals::Terminals::default(),
            chat_tabs,
            launchers: crate::launcher::Panes::default(),
            keys: keys::Handing::default(),
            kept,
            swipe: spaces::Swipe::default(),
            sidebar_scroll: ScrollHandle::new(),
            focus,
            right_clicked_at: Point::default(),
            sidebar_hover: sidebar::Hover::default(),
            sidebar_top: sidebar::Top::new(cx),
            downloads,
            _updates: update_prompt::observe(cx),
            tab_hand: Rc::default(),
            row_hand: Rc::default(),
            mark_hand: Rc::default(),
            pinned_hand: Rc::default(),
            let_go_at: gone::Keys::default(),
            projects_followed: HashMap::new(),
            moves: cx.new(|_| moves::Asks::default()),
            chats_once_running: Vec::new(),
            making_ticks: None,
            _subscriptions,
        };
        shell.restore_window(cx);
        shell.follow_hosts(cx);
        shell.restore_pages(cx);
        shell.show_space(settings::get(cx).space, cx);
        shell.follow_projects(cx);
        shell.tell_sidebar_top(cx);
        shell
    }

    /// The settings changed: every terminal's program follows the app's theme, its tab shown or
    /// not, and the loose pages are those of the space shown. A pinned or a loose page shown
    /// stays shown wherever the tabs list it.
    fn settings_changed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.terminals.tell_theme(cx);
        self.follow_space_pages(cx);
    }

    fn open_settings(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_page(None, cx);
    }

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.set_sidebar_open(!self.sidebar_open, cx);
    }

    fn toggle_bottom_panel(
        &mut self,
        _: &ToggleBottomPanel,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_bottom_panel_open(!self.bottom_panel_open, cx);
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

    /// Opens `pane`, a new chat's, in a tab on the selected checkout, with the keyboard.
    pub(crate) fn open_new_chat(&mut self, pane: Pane, cx: &mut Context<Self>) {
        self.workspace.push_tab(Tab::Single(pane));
        self.keys_to_new_tab(PaneKind::Chat, cx);
        cx.notify();
    }

    pub fn new_tab(&mut self, kind: NewPane, cx: &mut Context<Self>) {
        match kind {
            NewPane::Terminal => self.new_terminal(cx),
            NewPane::Desktop => {
                self.desktop_pane(true, cx);
            }
            NewPane::Device => {
                self.device_pane(None, true, cx);
            }
            NewPane::Chat => {
                let pane = self.chat_pane(cx);
                return self.open_new_chat(pane, cx);
            }
            NewPane::Browser | NewPane::Launcher => {
                self.workspace.new_tab(kind);
            }
        }
        self.keys_to_new_tab(kind.kind(), cx);
        cx.notify();
    }

    /// What the sidebar slot holds: the sidebar on the glass.
    fn sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        SidebarFrame::new(self.sidebar_width(cx))
            .child(sidebar::sidebar(self, window, cx))
            .into_any_element()
    }

    /// What the islands beside the sidebar show: the Settings tab while it's in front, else the
    /// tab shown, coming into focus as it takes another's place (`into_focus`).
    fn main(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::palette(cx);
        let column = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(theme::GUTTER));
        if let Some(Front::Settings(tab)) = self.workspace.front() {
            let settings = settings_view::tab(&self.settings_pages, tab.page(), cx);
            let shown = self.shown_in_place();
            let area = div().flex_1().min_h_0().child(island(p).size_full().child(settings));
            return column.child(into_focus::over(area, shown)).into_any_element();
        }
        let content = self.workspace_content(p, window, cx);
        let shown = self.shown_in_place();
        column
            .child(into_focus::over(content, shown))
            .when(self.bottom_panel_open, |main| {
                main.child(island(p).flex_shrink_0().child(bottom::panel(p)))
            })
            .into_any_element()
    }

    fn workspace_content(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.make_shown(window, cx);
        self.tab_takes_keys(window, cx);
        let workspace = &self.workspace;
        let note = |text: &'static str| {
            island(p)
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(p.muted)
                .child(text)
                .into_any_element()
        };
        let content = match (workspace.tab_shown(), workspace.project(), workspace.branch()) {
            (Some(tab), ..) => self.tab_content(tab, cx),
            (None, None, _) if workspace.projects.is_empty() => {
                note("Add a project to see its worktrees here.")
            }
            (None, None, _) => note("No project selected."),
            (None, Some(_), None) => note("No checkout selected."),
            (None, Some(_), Some(_)) => {
                note("No tabs on this branch. ⌘T opens a tab, ⌘P opens a file.")
            }
        };
        pictures::watched(div().flex_1().min_h_0().child(content), self.shown_tab_key())
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        crate::budget::shell_rendered();
        let settings = self.workspace.settings_shown().is_some();
        let root = crate::key_repeat::track(div(), window, cx)
            .key_context(Self::root_keys(settings))
            .track_focus(&self.focus)
            .map(|root| Self::handle_actions(root, cx))
            .size_full();
        self.keys_follow_settings(settings, window, cx);
        self.tell_sight(window, cx);
        if let Some(page) = crate::browser::fullscreen::settle(window, cx) {
            return root.bg(gpui_kit::black()).child(page).into_any_element();
        }
        self.step_swipe(window, cx);
        self.making_ticks = crate::sight::tick_later(containers::working(self), window, cx);
        let p = theme::palette(cx);
        let width = self.sidebar_width(cx);
        let shown = self.move_rails(window, cx);
        let sidebar = (shown.open.0 > 0.).then(|| {
            let sidebar = self.sidebar(window, cx);
            slide_out(sidebar, width, shown.open.0).into_any_element()
        });
        let beside = theme::GUTTER + width * shown.open.0;
        let right = self.chat_details_room(window, cx);
        let hears = entering::hears_the_pointer(entering::Over::Panel, cx).into_any_element();
        let shown_here = self.workspace.checkout_shown();
        let environment =
            (self.right_panel).render(shown_here, ((beside, right), hears), window, cx);
        let panes = self.main(window, cx);
        let details = self.chat_details(window, cx);
        let card = div()
            .debug_selector(|| "shell-card".to_owned())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .mr(px(theme::GUTTER))
            .relative()
            .flex()
            .child(panes)
            .children(environment)
            .children(details)
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());

        root.font_family(theme::fonts::interface(cx))
            .relative()
            .flex()
            .flex_col()
            .when(gradient::current(cx).dots.is_empty(), |root| root.bg(p.rail_tint))
            .text_color(p.text)
            .child(backdrop::backdrop(cx))
            .child(self.frame(shown, (sidebar, card), window, cx))
            .child(div().h(px(theme::GUTTER)).flex_shrink_0())
            .child(pictures::taker())
            .into_any_element()
    }
}
