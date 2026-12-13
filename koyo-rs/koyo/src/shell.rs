//! The window (`docs/layout.md`): translucent rails around the sidebar on the glass and the
//! islands beside it, folded away with the sidebar in compact mode (`rails`). The sidebar slot
//! holds the sidebar, and the islands the tab shown: a checkout's, a pinned or a loose page's, or
//! the Settings tab's pages (`settings_tab`); right of a checkout's tab that holds a chat, the
//! chat's details in a sidebar of their own (`chat_details`).

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Div, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, Point, Render, ScrollHandle, Styled,
    Subscription, Window, div, px,
};

use crate::model::{Front, NewPane, Pane, PaneKind, SettingsTab, Tab, Win};
use crate::navigation::{OpenSettings, SettingsPage};
use crate::settings;
use crate::settings_view::{self, PageList};
use crate::theme::Palette;
use crate::theme::card::island;
use crate::{backdrop, bottom, chat_backdrop, gradient, keyboard, theme};

mod actions;
mod browser_tabs;
#[cfg(test)]
mod budget;
mod chat_details;
mod closing;
mod device_tabs;
mod edges;
mod editor_buttons;
mod editor_tab;
mod elements;
mod entering;
mod file_rows;
mod flight;
mod gone;
mod held_checkouts;
mod into_focus;
mod kept;
mod keys;
mod layout_menus;
mod leaving;
mod loose;
mod one_tab;
mod opening;
mod pane_header;
mod pictures;
mod pinned;
mod rails;
mod reopen;
mod reorder;
mod routed;
mod settings_tab;
mod shared;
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
mod torn;
mod unmade;
mod update_prompt;
mod visits;

#[cfg(feature = "visual-check")]
pub use actions::StopTerminal;
pub use actions::{
    CloseTab, EditTheme, Minimize, NewChat, NewTerminal, ReopenClosedTab, SwitchTab,
    ToggleBottomPanel, ToggleSidebar, Zoom, init,
};
pub(crate) use closing::{ToAsk, confirm};
use elements::drag_area;
use torn::{open_elsewhere, project_elsewhere, worktree_elsewhere};
pub use elements::{
    NEW_PAGE, action_button, add_project_row, ellipsized, glass, icon, icon_button,
    new_page_button, new_tab_button, project_error, resize_handle, row, row_shape, section_label,
    selectable, solid, tab_close_button,
};
pub use file_rows::{ROW, file_icon, file_label, file_name, file_row, relative};
pub use held_checkouts::HeldCheckouts;
pub use kept::{KeptWindow, live_shared, reopen};
pub use layout_menus::{address_bar_menu, sidebar_menu, tab_area, with_menu};
pub use loose::{loose_close, loose_list, loose_row, loose_spot, takes_tabs};
pub(crate) use one_tab::Place;
#[cfg(test)]
pub use pinned::{ClosePinned, PinnedMenu, RemovePinned, RepinAtCurrent, Unpin};
pub use pinned::{CopyToWorktree, hides_pinned_zone, pinned_picture, pinned_zone_says};
pub use reorder::{InHand, Keep, List, MOTION, Reorder, Row, RowInHand, TabHand, key_of, on_move};
pub use opening::{open_main_window, open_window};
pub(crate) use routed::heard_where_held;
pub use settings_tab::{settings_close, settings_row};
pub use shared::Shared;
use sidebar::{SidebarFrame, slide_out};
pub use splits::{Dragged, DraggedPane, drag_chip};
pub use splitting::{SplitDown, SplitRight};
#[cfg(all(target_os = "macos", feature = "visual-check"))]
pub use switcher::visual::run as check_switcher;
pub use tab_face::Face;
pub use tab_list::{tab_list, tab_row, title_with_end};
pub use tile_grid::{Arrange, Landing, TileGrid, TileHand};

pub struct Shell {
    /// The window this shell draws, as the tabs and the projects name the window holding them.
    pub win: Win,
    /// What every window draws: the projects, their tabs and what runs behind the panes.
    pub shared: Entity<Shared>,
    /// What the Settings tab's list of pages keeps while the tab's closed.
    settings_pages: Entity<PageList>,
    /// Closed, the window is in compact mode: the rails fold away with the sidebar.
    sidebar_open: bool,
    /// The sidebar's width while its edge is dragged, before it's saved.
    sidebar_dragged: Option<f32>,
    /// The right sidebar's width while its edge is dragged, before it's saved (`chat_details`).
    chat_details_dragged: Option<f32>,
    bottom_panel_open: bool,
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
    /// What's shown where a tab goes, coming into focus as it takes another's place.
    into_focus: Entity<into_focus::IntoFocus>,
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
    _subscriptions: [Subscription; 12],
}

impl Shell {
    /// The shell of window `win`, drawing what it holds of `shared`.
    pub fn new(
        window: &mut Window,
        shared: Entity<Shared>,
        win: Win,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let settings_pages = cx.new(|cx| PageList::new(window, cx));
        let downloads = cx.new(crate::browser::DownloadsButton::new);
        let into_focus = cx.new(|_| into_focus::IntoFocus::default());
        let _subscriptions = [
            settings::observe(cx),
            cx.observe_window_bounds(window, |this, window, cx| {
                crate::browser::fullscreen::window_resized(window, cx);
                this.note_frame(window, cx);
            }),
            cx.observe(&settings_pages, |_, _, cx| cx.notify()),
            cx.observe(&shared, |_, _, cx| cx.notify()),
            cx.observe_window_visibility(window, |this, visibility, window, cx| {
                this.tell_sight(window, cx);
                this.follow_selection(window, cx);
                if visibility.is_visible() {
                    window.refresh();
                    chat_backdrop::look_again(cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                keyboard::follow_focus(window, cx);
                keyboard::key_state(window);
                if window.is_window_active() {
                    (this.shared).update(cx, Shared::reload_projects);
                    crate::accounts::window_activated(cx);
                }
                cx.notify();
            }),
            cx.observe_in(&cx.entity(), window, |this, _, window, cx| {
                this.follow_shared(window, cx);
            }),
            cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx)),
            cx.on_focus_in(&focus, |_, window, cx| {
                keyboard::follow_focus(window, cx);
            }),
            crate::browser::profiles::on_change(cx, |this, cx| {
                if this.shared.read(cx).shows(this.win, SettingsPage::Browser) {
                    cx.notify();
                }
            }),
            cx.subscribe(&downloads, |_, _, _: &crate::browser::CameOrWent, cx| cx.notify()),
            Self::hear_escape(window, cx),
        ];
        Self::guard_closing(window, cx);
        let shell = Shell {
            win,
            shared,
            settings_pages,
            sidebar_open: settings::get(cx).sidebar_open_on_launch,
            sidebar_dragged: None,
            chat_details_dragged: None,
            bottom_panel_open: false,
            keys: keys::Handing::default(),
            swipe: spaces::Swipe::default(),
            sidebar_scroll: ScrollHandle::new(),
            focus,
            right_clicked_at: Point::default(),
            sidebar_hover: sidebar::Hover::default(),
            sidebar_top: sidebar::Top::new(cx),
            downloads,
            into_focus,
            _updates: update_prompt::observe(cx),
            tab_hand: Rc::default(),
            row_hand: Rc::default(),
            mark_hand: Rc::default(),
            pinned_hand: Rc::default(),
            _subscriptions,
        };
        shell.tell_sidebar_top(cx);
        shell.held_open(window, cx);
        shell.note_frame(window, cx);
        shell
    }

    /// Follows what the window shows, after any change to the shell and to what it draws (the
    /// shared state, which tells every shell of each change): the tab shown is stamped as
    /// looked at, the space follows the main window's project, the right panel's checkouts gone are
    /// let go of, the right panel follows the selection, what the shown tab needs is made, and
    /// the sidebar's top and the popups follow what's shown.
    fn follow_shared(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let by = self.win;
        self.shared.update(cx, |shared, cx| {
            shared.workspace.stamp_shown(by);
            shared.follow_space(cx);
        });
        self.follow_selection(window, cx);
        self.make_shown(window, cx);
        self.tell_sidebar_top(cx);
        let shown = self.shared.read(cx).shown_in_place(by);
        let length = settings::get(cx).focus_fade();
        (self.into_focus).update(cx, |focusing, cx| focusing.show((shown, length), cx));
        let workspace = &self.shared.read(cx).workspace;
        let pane = (workspace.tab_shown(by)).map(|tab| tab.first().id);
        let settings = workspace.settings_shown(by).map(SettingsTab::page);
        let showing = (settings, self.sidebar_open, pane);
        crate::popup::showing(window.window_handle(), &showing, cx);
    }

    /// Shows the Settings tab, the main window's alone: asked for in a window torn off, it goes
    /// on to the app, which shows it in the main window (`main.rs`).
    fn open_settings(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        if self.win != Win::Main {
            return cx.propagate();
        }
        let by = self.win;
        (self.shared).update(cx, |shared, cx| shared.open_settings_page(by, None, cx));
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

    /// Opens `pane`, a new chat's, in a tab on the selected checkout, with the keyboard.
    pub(crate) fn open_new_chat(&mut self, pane: Pane, cx: &mut Context<Self>) {
        let by = self.win;
        self.shared.update(cx, |shared, cx| {
            shared.workspace.push_tab(by, Tab::Single(pane));
            cx.notify();
        });
        self.keys_to_new_tab(PaneKind::Chat, cx);
        cx.notify();
    }

    pub fn new_tab(&mut self, kind: NewPane, cx: &mut Context<Self>) {
        let by = self.win;
        match kind {
            NewPane::Terminal => self.new_terminal(cx),
            NewPane::Chat => {
                let pane = self.shared.update(cx, Shared::chat_pane);
                return self.open_new_chat(pane, cx);
            }
            NewPane::Desktop => self.shared.update(cx, |shared, cx| {
                shared.desktop_pane(by, true, cx);
                cx.notify();
            }),
            NewPane::Device => self.shared.update(cx, |shared, cx| {
                shared.device_pane(by, None, true, cx);
                cx.notify();
            }),
            NewPane::Browser | NewPane::Launcher => {
                self.shared.update(cx, |shared, cx| {
                    shared.workspace.new_tab(by, kind);
                    cx.notify();
                });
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
        let shared = self.shared.read(cx);
        if let Some(Front::Settings(tab)) = shared.workspace.front(self.win) {
            let settings = settings_view::tab(&self.settings_pages, tab.page(), cx);
            let area = div()
                .flex_1()
                .min_h_0()
                .child(island(p).size_full().child(settings));
            return column
                .child(into_focus::over(area, self.into_focus.clone()))
                .into_any_element();
        }
        let content = self.workspace_content(p, window, cx);
        column
            .child(into_focus::over(content, self.into_focus.clone()))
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
        let shared = self.shared.read(cx);
        let workspace = &shared.workspace;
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
        let (elsewhere, front) = (
            shared.project_elsewhere(self.win),
            window.is_window_active(),
        );
        let content = match (
            workspace.tab_shown(self.win),
            workspace.project(self.win),
            workspace.branch(self.win),
        ) {
            (_, Some(project), _) if let Some(at) = elsewhere => {
                project_elsewhere(at, project.name.clone(), (p, front), cx)
            }
            (_, _, Some(unit)) if let Some(at) = shared.checkout_elsewhere(self.win) => {
                worktree_elsewhere(at, unit.name(), (p, front), cx)
            }
            (Some(tab), ..) => match shared.shown_elsewhere(self.win) {
                Some(at) => open_elsewhere(at, tab, (p, front), cx),
                None => self.tab_content(tab, cx),
            },
            (None, None, _) if workspace.projects.is_empty() => {
                note("Add a project to see its worktrees here.")
            }
            (None, None, _) => note("No project selected."),
            (None, Some(_), None) => note("No checkout selected."),
            (None, Some(_), Some(_)) => {
                note("No tabs on this branch. ⌘T opens a tab, ⌘P opens a file.")
            }
        };
        pictures::watched(
            div().flex_1().min_h_0().child(content),
            shared.shown_tab_key(self.win),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        crate::budget::shell_rendered();
        let settings = (self.shared.read(cx).workspace)
            .settings_shown(self.win)
            .is_some();
        let root = crate::key_repeat::track(div(), window, cx)
            .key_context(Self::root_keys(settings))
            .track_focus(&self.focus)
            .map(|root| Self::handle_actions(root, cx))
            .size_full();
        self.keys_follow_settings(settings, window, cx);
        self.tell_sight(window, cx);
        if let Some(page) = crate::browser::fullscreen::settle(window, &self.pages_held(), cx) {
            return root.bg(gpui_kit::black()).child(page).into_any_element();
        }
        self.step_swipe(window, cx);
        let p = theme::palette(cx);
        let width = self.sidebar_width(cx);
        let shown = self.move_rails(window, cx);
        let sidebar = (shown.open.0 > 0.).then(|| {
            let sidebar = self.sidebar(window, cx);
            slide_out(sidebar, width, shown.open.0).into_any_element()
        });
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
            .children(details)
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());

        root.font_family(theme::fonts::interface(cx))
            .relative()
            .flex()
            .flex_col()
            .when(gradient::current(cx).dots.is_empty(), |root| {
                root.bg(p.rail_tint)
            })
            .text_color(p.text)
            .when(self.win == Win::Main, |root| {
                root.child(torn::heard_let_go(self, cx))
            })
            .child(backdrop::backdrop(cx))
            .child(self.frame(shown, (sidebar, card), window, cx))
            .child(div().h(px(theme::GUTTER)).flex_shrink_0())
            .child(pictures::taker())
            .child(pictures::window::taker())
            .into_any_element()
    }
}
