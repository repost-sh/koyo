//! A worktree's terminal group as its pane draws it: the terminal it shows, and beside it, on
//! the side Settings → Terminal says, the list of its terminals while it has more than one, drawn
//! on the terminals' own background. Each
//! row names its terminal and says how it's doing; pressed, its terminal is shown and takes the
//! keyboard; its × ends it, asking first while its program is busy; its menu takes it out into a
//! tab of its own or puts the list on the other side. The list is dragged wider or narrower by
//! its inner edge. A terminal of its own is put back in its worktree's group from its tab's menu.

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, Context, DragMoveEvent, ElementId, Empty, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use koyo_seam::keyboard::Intent;
use koyo_term_control::Status;

use super::header::{dot, element_key};
use crate::model::{Content, Grouped, Pane, Tab, TermRef, TerminalGroup, Workspace};
use crate::pane::{ROW_GLYPH, row_sized, sized_close_button};
use crate::settings::{self, ListSide, SetTerminalListSide};
use crate::shell::{
    Shell, at_end, cut_to_fit, end_place, resize_handle, row, shown_on_hover, with_menu,
};
use crate::symbol::symbol;
use crate::theme::{self, Palette};

/// The list's width until the person drags it, and the least and most it takes.
const LIST: f32 = 180.;
const MIN_LIST: f32 = 120.;
const MAX_LIST: f32 = 360.;
/// The name the rows' hover goes by, which shows a row's ×.
const ROW_GROUP: &str = "terminal-group-row";

/// Takes terminal `0` out of its worktree's terminal group into a tab of its own.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = koyo, no_json)]
pub struct MoveTerminalToTab(pub TermRef);

/// Puts the terminal of pane `0`, a terminal of its own, back in its worktree's terminal group.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = koyo, no_json)]
pub struct MoveTerminalToGroup(pub u64);

/// Ends terminal `0` of a terminal group, as its row's × does.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = koyo, no_json)]
pub struct EndGroupedTerminal(pub TermRef);

/// The drag payload while a group's list edge is dragged: the group's pane.
#[derive(Clone)]
pub struct ListResize(u64);

impl Render for ListResize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Shell {
    /// What pane `pane`, holding terminal group `group`, shows: `shown`, its terminal shown,
    /// with the list of its terminals beside it while it has more than one.
    pub(crate) fn terminal_group_pane(
        &self,
        pane: u64,
        group: &TerminalGroup,
        shown: AnyElement,
        p: Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        if group.terminals().len() < 2 {
            return shown;
        }
        let side = settings::get(cx).terminal_list_side;
        let width = self.shared.read(cx).terminals.list_width.unwrap_or(LIST);
        let rows = (group.terminals().iter()).map(|grouped| {
            self.group_row(grouped, grouped.terminal == group.shown().terminal, p, cx)
        });
        let edge = resize_handle("terminal-group-edge", ListResize(pane));
        let edge = match side {
            ListSide::Left => edge.right(px(-3.)),
            ListSide::Right => edge.left(px(-3.)),
        };
        let list = div()
            .id(("terminal-group-list", pane))
            .debug_selector(move || format!("terminal-group-list-{pane}"))
            .relative()
            .h_full()
            .w(px(width))
            .flex_shrink_0()
            .bg(theme::terminal::look(cx).ground())
            .border_color(p.hairline)
            .map(|list| match side {
                ListSide::Left => list.border_r_1(),
                ListSide::Right => list.border_l_1(),
            })
            .child(
                div()
                    .id(("terminal-group-rows", pane))
                    .size_full()
                    .overflow_y_scroll()
                    .py_1()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .children(rows),
            )
            .child(edge);
        let list = with_menu(list, |_, cx| side_menu(NativeMenu::new(), cx));
        let shown = div().flex_1().min_w_0().h_full().child(shown);
        div()
            .size_full()
            .flex()
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<ListResize>, _, cx| {
                    if event.drag(cx).0 != pane {
                        return;
                    }
                    let bounds = event.bounds;
                    let width = match side {
                        ListSide::Left => event.event.position.x - bounds.left(),
                        ListSide::Right => bounds.right() - event.event.position.x,
                    };
                    let width = Some(f32::from(width).clamp(MIN_LIST, MAX_LIST));
                    this.shared.update(cx, |shared, cx| {
                        shared.terminals.list_width = width;
                        cx.notify();
                    });
                }),
            )
            .map(|row| match side {
                ListSide::Left => row.child(list).child(shown),
                ListSide::Right => row.child(shown).child(list),
            })
            .into_any_element()
    }

    /// The row of `grouped` in its group's list, lit while it's the one `shown`.
    fn group_row(
        &self,
        grouped: &Grouped,
        shown: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<gpui_kit::Div> {
        let terminal = grouped.terminal.clone();
        let key = element_key(&terminal);
        let status = self.shared.read(cx).terminal_state(&terminal).map(|state| state.status);
        let stopped = terminal.clone();
        let close_id = ElementId::Name(format!("terminal-group-close-{key}").into());
        let close = sized_close_button(close_id, ROW_GLYPH, p).on_click(cx.listener(
            move |this, _, window, cx| {
                cx.stop_propagation();
                this.stop_terminal(&stopped, window, cx);
            },
        ));
        let said = status.map(|status| at_end(div().child(dot(status, p)), ROW_GROUP));
        let end = (end_place().children(said)).child(shown_on_hover(row_sized(close), ROW_GROUP));
        let selector = format!("terminal-group-row-{}", terminal.handle);
        let picked = terminal.clone();
        let row = row(ElementId::Name(format!("terminal-group-row-{key}").into()), shown, p)
        .debug_selector(move || selector)
        .group(ROW_GROUP)
        .mx_1()
        .text_color(if shown { p.text } else { p.muted })
        .child(symbol("terminal", 12.))
        .child(cut_to_fit(grouped.title.clone()).flex_1())
        .child(end)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.pick_grouped(&picked, Intent::GroupedTerminal, window, cx);
        }));
        let ended = status == Some(Status::Exited);
        with_menu(row, move |_, cx| row_menu(&terminal, ended, cx))
    }

    /// Shows `terminal` of its group, and gives it the keyboard, as `intent` asks.
    pub(crate) fn pick_grouped(
        &mut self,
        terminal: &TermRef,
        intent: Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let by = self.win;
        let change = |workspace: &mut Workspace| workspace.show_terminal(by, terminal);
        self.change_then_focus(change, intent, window, cx);
    }

    /// Makes `change` to the workspace, then gives the pane it answers the keyboard, its tab
    /// shown, as `intent` asks: a terminal moved, or picked in its group.
    fn change_then_focus(
        &mut self,
        change: impl FnOnce(&mut Workspace) -> Option<u64>,
        intent: Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.shared.update(cx, |shared, cx| {
            let pane = change(&mut shared.workspace);
            cx.notify();
            pane
        });
        if let Some(pane) = pane {
            self.focus_pane(pane, intent, window, cx);
        }
    }
}

/// A group's row's menu: `terminal` out into a tab of its own, or stopped, closed once its
/// program `ended`; the list on the other side.
fn row_menu(terminal: &TermRef, ended: bool, cx: &App) -> NativeMenu {
    let end = if ended {
        "Close Terminal"
    } else {
        "Stop Terminal"
    };
    let menu = NativeMenu::new()
        .menu("Move to New Tab", Box::new(MoveTerminalToTab(terminal.clone())))
        .menu(end, Box::new(EndGroupedTerminal(terminal.clone())))
        .separator();
    side_menu(menu, cx)
}

/// `menu` with the item that puts the groups' lists on the other side.
fn side_menu(menu: NativeMenu, cx: &App) -> NativeMenu {
    let other = settings::get(cx).terminal_list_side.other();
    let label = match other {
        ListSide::Left => "Move List to the Left",
        ListSide::Right => "Move List to the Right",
    };
    menu.menu(label, Box::new(SetTerminalListSide(other)))
}

/// `element`, a tab's row or chip, with the menu of a terminal of its own when the tab is one alone:
/// back into its worktree's group.
pub fn with_tab_menu<E: gpui_kit::InteractiveElement>(element: E, tab: &Tab) -> E {
    match tab {
        Tab::Single(pane) => with_alone_menu(element, pane),
        Tab::Split(_) => element,
    }
}

/// `element`, a tab's or a pane's header, with the menu of a terminal of its own when `pane` is
/// one: back into its worktree's group.
pub fn with_alone_menu<E: gpui_kit::InteractiveElement>(element: E, pane: &Pane) -> E {
    let Content::Terminal(_) = pane.content else {
        return element;
    };
    let pane = pane.id;
    with_menu(element, move |_, _| {
        NativeMenu::new().menu("Move to Terminal Group", Box::new(MoveTerminalToGroup(pane)))
    })
}

/// What the window does with a group's rows' menus and a terminal of its own's.
pub fn handle_actions(root: gpui_kit::Div, cx: &mut Context<Shell>) -> gpui_kit::Div {
    let moved = Intent::GroupedTerminal;
    root.on_action(cx.listener(
        move |this, MoveTerminalToTab(terminal): &MoveTerminalToTab, window, cx| {
            let detach = |workspace: &mut Workspace| workspace.detach_terminal(terminal);
            this.change_then_focus(detach, moved, window, cx);
        },
    ))
    .on_action(cx.listener(
        move |this, MoveTerminalToGroup(pane): &MoveTerminalToGroup, window, cx| {
            let pane = *pane;
            this.change_then_focus(|workspace| workspace.attach_terminal(pane), moved, window, cx);
        },
    ))
    .on_action(cx.listener(
        |this, EndGroupedTerminal(terminal): &EndGroupedTerminal, window, cx| {
            this.stop_terminal(terminal, window, cx);
        },
    ))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Entity, TestAppContext};
    use koyo_term_control::Status;

    use super::{MoveTerminalToGroup, MoveTerminalToTab};
    use crate::model::{PaneKind, TermRef, Win};
    use crate::settings::{self, ListSide, SetTerminalListSide};
    use crate::shell::Shell;
    use crate::terminals::stop::tests::grouped;
    use crate::test_support::{draw, repo, select, shell_with, terminal_record as record};

    /// The selected checkout's tabs, each as its panes' kinds, and its group's terminals.
    fn laid_out(shell: &Entity<Shell>, cx: &TestAppContext) -> (Vec<Vec<PaneKind>>, Vec<TermRef>) {
        shell.read_with(cx, |shell, cx| {
            let unit = shell.shared.read(cx).workspace.branch(Win::Main).unwrap();
            let tabs = (unit.tabs().iter())
                .map(|tab| tab.panes().iter().map(|pane| pane.kind()).collect())
                .collect();
            let group = unit
                .terminal_group()
                .and_then(|(_, pane)| pane.terminal_group());
            (
                tabs,
                group
                    .map(|group| group.held().cloned().collect())
                    .unwrap_or_default(),
            )
        })
    }

    #[gpui_kit::test]
    fn a_rows_menu_takes_its_terminal_out_and_a_lone_terminals_puts_it_back(
        cx: &mut TestAppContext,
    ) {
        let root = repo("terminal-group-menus", &[("README.md", "hi\n")]);
        let (window, shell) = shell_with(&[&root], cx);
        select(&shell, &root, cx);
        let worktree = root.to_str().unwrap();
        let zsh = grouped(&shell, &record("zsh", worktree, Status::Prompt, ""), cx);
        let web = grouped(&shell, &record("web", worktree, Status::Running, "output"), cx);
        draw(window, cx);
        let both = vec![zsh.clone(), web.clone()];
        assert_eq!(laid_out(&shell, cx), (vec![vec![PaneKind::TerminalGroup]], both.clone()));

        cx.dispatch_action(window, MoveTerminalToTab(web.clone()));
        draw(window, cx);
        let tabs = vec![vec![PaneKind::TerminalGroup], vec![PaneKind::Terminal]];
        assert_eq!(laid_out(&shell, cx), (tabs, vec![zsh]));
        let alone = shell.read_with(cx, |shell, cx| {
            let workspace = &shell.shared.read(cx).workspace;
            workspace
                .find_pane(|pane| pane.holds_terminal(&web))
                .unwrap()
                .1
        });

        cx.dispatch_action(window, MoveTerminalToGroup(alone));
        draw(window, cx);
        assert_eq!(laid_out(&shell, cx), (vec![vec![PaneKind::TerminalGroup]], both));

        let side = cx.read(|cx| settings::get(cx).terminal_list_side);
        assert_eq!(side, ListSide::Right, "the list starts on the right");
        cx.dispatch_action(window, SetTerminalListSide(side.other()));
        draw(window, cx);
        let side = cx.read(|cx| settings::get(cx).terminal_list_side);
        assert_eq!(side, ListSide::Left, "the list's menu moves it to the other side");
    }

    #[gpui_kit::test]
    fn what_a_terminal_the_group_doesnt_show_is_doing_is_drawn_in_its_row(cx: &mut TestAppContext) {
        let root = repo("terminal-group-rows-drawn", &[("README.md", "hi\n")]);
        let (window, shell) = shell_with(&[&root], cx);
        select(&shell, &root, cx);
        let worktree = root.to_str().unwrap();
        let web = record("web", worktree, Status::Running, "output");
        let web = grouped(&shell, &web, cx);
        grouped(&shell, &record("zsh", worktree, Status::Prompt, ""), cx);
        draw(window, cx);
        let drawn = shell.read_with(cx, |shell, cx| (shell.shared.read(cx)).terminal_drawn(&web));
        assert!(drawn, "its row's dot shows it, though zsh is the one shown");
    }
}
