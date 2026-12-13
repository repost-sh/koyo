//! What the islands beside the sidebar show: the Settings tab's pages while that tab is in front,
//! else the tab shown, coming into focus as it takes another's place (`into_focus`), with the
//! bottom panel under it while that's open. Where a project, a worktree or the tab shown is held
//! by another window, they say so instead (`torn`), and where there's no tab to show, why.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, IntoElement, ParentElement as _, Styled, Window, div, px,
};

use super::torn::{open_elsewhere, project_elsewhere, worktree_elsewhere};
use super::{Shell, into_focus, pictures};
use crate::model::Front;
use crate::settings_view;
use crate::theme::Palette;
use crate::theme::card::island;
use crate::{bottom, theme};

impl Shell {
    /// What the islands beside the sidebar show: the Settings tab while it's in front, else the
    /// tab shown, coming into focus as it takes another's place (`into_focus`).
    pub(super) fn main(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
        let apart = workspace.apart_shown(self.win);
        let content = match (
            workspace.tab_shown(self.win),
            workspace.project(self.win),
            workspace.branch(self.win),
        ) {
            (Some(tab), ..) if apart => match shared.loose_elsewhere(self.win) {
                Some(at) => open_elsewhere(at, (tab, Shell::restore_loose), (p, front), cx),
                None => self.tab_content(tab, cx),
            },
            (_, Some(project), _) if let Some(at) = elsewhere => {
                project_elsewhere(at, project.name.clone(), (p, front), cx)
            }
            (_, _, Some(unit)) if let Some(at) = shared.checkout_elsewhere(self.win) => {
                worktree_elsewhere(at, unit.name(), (p, front), cx)
            }
            (Some(tab), ..) => match shared.shown_elsewhere(self.win) {
                Some(at) => open_elsewhere(at, (tab, Shell::restore_tab), (p, front), cx),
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
