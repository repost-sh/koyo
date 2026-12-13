//! What the main window shows in place of a tab, a worktree or a project another window holds: what it
//! is, that it's open in another window, the button that brings that window in front and the
//! link that brings what it holds back here, both in the accent while the window is in front and
//! in grey while it isn't, as the recording has them.

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::model::{Spot, Tab, Win};
use crate::shell::tab_face::Face;
use crate::shell::{Shared, Shell, icon};
use crate::theme::Palette;
use crate::theme::card::island;

/// What the main window shows in place of the tab `tab` at `at` another window holds, the window
/// in front as `front` says.
pub(in crate::shell) fn open_elsewhere(
    at: (usize, usize, usize),
    tab: &Tab,
    (p, front): (Palette, bool),
    cx: &Context<Shell>,
) -> AnyElement {
    let faces = Face::all(tab);
    let titles: Vec<&str> = faces.iter().map(|face| face.title.as_ref()).collect();
    let card = Card {
        icon: faces.first().map(|face| face.icon(22.)),
        title: titles.join("  ·  ").into(),
        says: "This tab is open in another window.",
    };
    let go = move |this: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
        this.go_to_window(at, cx);
    };
    let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        this.restore_tab(at, window, cx);
    };
    card.drawn((go, back), (p, front), cx)
}

/// What the main window shows in place of the project at `project`, another window holding it,
/// the window in front as `front` says.
pub(in crate::shell) fn project_elsewhere(
    project: usize,
    name: SharedString,
    (p, front): (Palette, bool),
    cx: &Context<Shell>,
) -> AnyElement {
    let card = Card {
        icon: Some(icon(IconName::FolderOpen, 22.).into_any_element()),
        title: name,
        says: "This project is open in another window.",
    };
    let go = move |this: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
        this.go_to_project_window(project, cx);
    };
    let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        this.restore_project(project, window, cx);
    };
    card.drawn((go, back), (p, front), cx)
}

/// What the main window shows in place of the worktree at `at`, as `(project, branch)`, named
/// `name`, another window holding it, the window in front as `front` says.
pub(in crate::shell) fn worktree_elsewhere(
    at: (usize, usize),
    name: SharedString,
    (p, front): (Palette, bool),
    cx: &Context<Shell>,
) -> AnyElement {
    let card = Card {
        icon: Some(icon(IconName::GitBranch, 22.).into_any_element()),
        title: name,
        says: "This worktree is open in another window.",
    };
    let go = move |this: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
        let shared = this.shared.read(cx);
        let held = (shared.workspace.unit(at.0, at.1)).map(crate::model::BranchUnit::holder);
        this.bring_in_front(held, cx);
    };
    let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        this.restore_worktree(at, window, cx);
    };
    card.drawn((go, back), (p, front), cx)
}

/// What a place of something open elsewhere says.
struct Card {
    icon: Option<AnyElement>,
    title: SharedString,
    says: &'static str,
}

impl Card {
    /// The place, `go` bringing the window holding it in front and `back` bringing it here: the
    /// button a pill tinted with the accent and the link in it while the window is in front, as
    /// `front` says, both grey while it isn't.
    fn drawn(
        self,
        (go, back): (
            impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
            impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
        ),
        (p, front): (Palette, bool),
        cx: &Context<Shell>,
    ) -> AnyElement {
        let (tint, ink) = if front {
            (p.accent.opacity(0.16), p.accent)
        } else {
            (p.hover, p.muted)
        };
        let badge = div()
            .size(px(44.))
            .rounded(px(10.))
            .bg(p.hover)
            .flex()
            .items_center()
            .justify_center()
            .children(self.icon);
        let go = div()
            .id("open-elsewhere-go")
            .debug_selector(|| "open-elsewhere-go".to_owned())
            .h(px(28.))
            .px(px(14.))
            .flex()
            .items_center()
            .rounded_full()
            .bg(tint)
            .cursor_pointer()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink)
            .child("Go to Window")
            .on_click(cx.listener(move |this, _, window, cx| go(this, window, cx)));
        let back = div()
            .id("open-elsewhere-restore")
            .debug_selector(|| "open-elsewhere-restore".to_owned())
            .mt_2()
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .text_sm()
            .text_color(ink)
            .child("Restore to This Window")
            .child(icon(IconName::Undo2, 13.))
            .on_click(cx.listener(move |this, _, window, cx| back(this, window, cx)));
        let title = div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.text)
            .child(self.title);
        island(p)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(badge)
            .child(title)
            .child(div().text_sm().text_color(p.muted).child(self.says))
            .child(div().mt_2().child(go))
            .child(back)
            .into_any_element()
    }
}

impl Shell {
    /// Brings the window holding the project at `project` in front.
    pub(crate) fn go_to_project_window(&self, project: usize, cx: &mut App) {
        let shared = self.shared.read(cx);
        let held = (shared.workspace.projects.get(project)).map(crate::model::Project::held);
        self.bring_in_front(held, cx);
    }

    /// Brings the window `holder` in front, while it's open.
    pub(super) fn bring_in_front(&self, holder: Option<Win>, cx: &mut App) {
        let shared = self.shared.read(cx);
        let Some((handle, _)) = holder.and_then(|held| shared.window(held)) else {
            return;
        };
        let _ = handle.update(cx, |_, window, _| window.activate_window());
    }
}

impl Shared {
    /// The project window `by` shows, by its place, while another window holds it: what the main
    /// window shows in its place is that it's open there.
    pub(in crate::shell) fn project_elsewhere(&self, by: Win) -> Option<usize> {
        let at = self.workspace.active_project(by)?;
        (self.workspace.projects[at].held_elsewhere(by)).then_some(at)
    }

    /// The worktree window `by` selected, as `(project, branch)`, while another window holds it
    /// whole: what the main window shows in its place is that it's open there.
    pub(in crate::shell) fn checkout_elsewhere(&self, by: Win) -> Option<(usize, usize)> {
        let (project, branch) = self.workspace.selected_checkout(by)?;
        (self.workspace.unit(project, branch)?.held_elsewhere(by)).then_some((project, branch))
    }

    /// Where the checkout's tab window `by` shows is, as `(project, branch, tab)`, while another
    /// window holds it: what the main window shows in its place is that it's open there.
    pub(in crate::shell) fn shown_elsewhere(&self, by: Win) -> Option<(usize, usize, usize)> {
        let at = self.workspace.shown_checkout_tab(by)?;
        let holder = self.workspace.holder_of(Spot::Checkout(at.0, at.1, at.2));
        (holder != by).then_some(at)
    }
}
