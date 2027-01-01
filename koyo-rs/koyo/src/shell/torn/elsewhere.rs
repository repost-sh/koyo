//! What the main window shows in place of a tab, a worktree or a project another window holds: what it
//! is, that it's open in another window, the button that brings that window in front and the
//! link that brings what it holds back here, both in the accent while the window is in front and
//! in grey while it isn't, as the recording has them.

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::model::{Spot, Tab, Win};
use crate::shell::tab_face::Face;
use crate::shell::{Shared, Shell, icon};
use crate::theme::Palette;
use crate::theme::card::island;

/// What the main window shows in place of the tab `tab` at `at`, a checkout's tab or a loose page,
/// that window `holder` holds, the window in front as `front` says: `back` brings it here.
pub(in crate::shell) fn open_elsewhere<A: Copy + 'static>(
    Elsewhere {
        at,
        holder,
        restores,
    }: Elsewhere<A>,
    (tab, back): (&Tab, Back<A>),
    (p, front): (Palette, bool),
    cx: &Context<Shell>,
) -> AnyElement {
    let faces = Face::all(tab, None, crate::providers::dark(cx));
    let titles: Vec<&str> = faces.iter().map(|face| face.title.as_ref()).collect();
    let card = Card {
        icon: faces.first().map(|face| face.icon(22.)),
        title: titles.join("  ·  ").into(),
        says: "This tab is open in another window.",
        holder,
        restores,
    };
    let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        back(this, at, window, cx);
    };
    card.drawn(back, (p, front), cx)
}

/// What brings what's at `A` back into a window: [`Shell::restore_tab`] or [`Shell::restore_loose`].
type Back<A> = fn(&mut Shell, A, &Window, &mut Context<Shell>);

/// What the main window shows in place of the project at `project`, named `name`, that window
/// `holder` holds, the window in front as `front` says.
pub(in crate::shell) fn project_elsewhere(
    Elsewhere {
        at: project,
        holder,
        restores,
    }: Elsewhere<usize>,
    name: SharedString,
    (p, front): (Palette, bool),
    cx: &Context<Shell>,
) -> AnyElement {
    let card = Card {
        icon: Some(icon(IconName::FolderOpen, 22.).into_any_element()),
        title: name,
        says: "This project is open in another window.",
        holder,
        restores,
    };
    let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        this.restore_project(project, window, cx);
    };
    card.drawn(back, (p, front), cx)
}

/// What the main window shows in place of the worktree at `at`, as `(project, branch)`, named
/// `name`, that window `holder` holds, the window in front as `front` says.
pub(in crate::shell) fn worktree_elsewhere(
    Elsewhere {
        at,
        holder,
        restores,
    }: Elsewhere<(usize, usize)>,
    name: SharedString,
    (p, front): (Palette, bool),
    cx: &Context<Shell>,
) -> AnyElement {
    let card = Card {
        icon: Some(icon(IconName::GitBranch, 22.).into_any_element()),
        title: name,
        says: "This worktree is open in another window.",
        holder,
        restores,
    };
    let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        this.restore_worktree(at, window, cx);
    };
    card.drawn(back, (p, front), cx)
}

/// Something another window holds, as a window shows it in its place: where it is, the window
/// holding it, and whether it comes back to this window ([`crate::model::Workspace::comes_back_to`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) struct Elsewhere<A> {
    pub at: A,
    pub holder: Win,
    pub restores: bool,
}

/// What a place of something open elsewhere says, the window holding it, and whether it comes
/// back here.
struct Card {
    icon: Option<AnyElement>,
    title: SharedString,
    says: &'static str,
    holder: Win,
    restores: bool,
}

impl Card {
    /// The place, its button bringing the window holding it in front and `back` bringing it
    /// here: the button a pill tinted with the accent and the link in it while the window is in
    /// front, as `front` says, both grey while it isn't.
    fn drawn(
        self,
        back: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
        (p, front): (Palette, bool),
        cx: &Context<Shell>,
    ) -> AnyElement {
        let holder = self.holder;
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
            .on_click(cx.listener(move |this, _, _, cx| {
                this.shared
                    .update(cx, |shared, cx| shared.bring_in_front(holder, cx));
            }));
        let back = self.restores.then(|| {
            div()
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
                .on_click(cx.listener(move |this, _, window, cx| back(this, window, cx)))
        });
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
            .children(back)
            .into_any_element()
    }
}

impl Shared {
    /// The project window `by` shows, by its place, while another window holds it: what the
    /// window shows in its place is that it's open there.
    pub(in crate::shell) fn project_elsewhere(&self, by: Win) -> Option<Elsewhere<usize>> {
        let at = self.workspace.active_project(by)?;
        self.elsewhere(by, at, self.workspace.project_holder(at))
    }

    /// The worktree window `by` selected, as `(project, branch)`, while another window holds it
    /// whole: what the window shows in its place is that it's open there.
    pub(in crate::shell) fn checkout_elsewhere(
        &self,
        by: Win,
    ) -> Option<Elsewhere<(usize, usize)>> {
        let at = self.workspace.selected_checkout(by)?;
        self.elsewhere(by, at, self.workspace.unit_holder(at.0, at.1))
    }

    /// Where the checkout's tab window `by` shows is, as `(project, branch, tab)`, while another
    /// window holds it: what the window shows in its place is that it's open there.
    pub(in crate::shell) fn shown_elsewhere(
        &self,
        by: Win,
    ) -> Option<Elsewhere<(usize, usize, usize)>> {
        let at = self.workspace.shown_checkout_tab(by)?;
        let holder = self.workspace.holder_of(Spot::Checkout(at.0, at.1, at.2));
        self.elsewhere(by, at, holder)
    }

    /// The loose page window `by` shows, by its key, while another window holds it: what the
    /// window shows in its place is that it's open there.
    pub(in crate::shell) fn loose_elsewhere(&self, by: Win) -> Option<Elsewhere<u64>> {
        let key = self.workspace.apart_shown_key(by)?;
        self.elsewhere(by, key, self.workspace.loose_holder(key)?)
    }

    /// What's at `at`, held by `holder`, as window `by` shows it in its place: none unless a
    /// window torn off other than `by` holds it.
    fn elsewhere<A>(&self, by: Win, at: A, holder: Win) -> Option<Elsewhere<A>> {
        holder.elsewhere_from(by).then(|| Elsewhere {
            at,
            holder,
            restores: self.workspace.comes_back_to(by, holder),
        })
    }
}
