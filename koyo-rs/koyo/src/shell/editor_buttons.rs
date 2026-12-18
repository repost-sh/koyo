//! The selected worktree's Editor buttons (`docs/layout.md`, Changes), in the header of each
//! of its chats and terminals. Changes shows what changed in the worktree's Editor, in the
//! workbench's own Source Control: a dot on it while there are changes, the lines they add
//! and remove in its tooltip. Editor, under the Editor's own mark, shows the Editor as it is.
//! Either way the Editor is beside the pane whose button it was (`one_tab`'s `Place::Beside`).

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Div, InteractiveElement as _, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use super::Shell;
use super::one_tab::Place;
use crate::browser::editor;
use crate::editor::{Show, ShowChanges, ShowEditor};
use crate::theme::{self, header};

/// The dot on the Changes button while there are changes, and how far in from its corner.
const DOT: f32 = 6.;
const DOT_IN: f32 = 2.;
/// How big the Editor's mark is on its button: its lines are finer than a glyph's, so it's a
/// little bigger than one.
const MARK: f32 = 15.;

impl Shell {
    /// The buttons for the header of pane `id`, Changes then Editor; none with no worktree
    /// selected.
    pub(super) fn editor_buttons(&self, id: u64, cx: &Context<Self>) -> Option<[Stateful<Div>; 2]> {
        let (shared, by) = (self.shared.read(cx), self.win);
        let (project, branch) = shared.workspace.selected_checkout(by)?;
        let root = shared.workspace.branch(by)?.worktree.path.as_path();
        let (added, removed) = shared.checkouts.totals_in(by, root);
        let any = added + removed > 0;
        let p = theme::palette(cx);
        let tip = if any {
            format!("Changes +{added} −{removed}")
        } else {
            "Changes".to_owned()
        };
        let name = "show-changes";
        let changes = header::button((name, id), IconName::FileDiff, false, p)
            .debug_selector(move || format!("{name}-{project}-{branch}"))
            .when(any, |button| {
                button.child(
                    div()
                        .absolute()
                        .top(px(DOT_IN))
                        .right(px(DOT_IN))
                        .size(px(DOT))
                        .rounded_full()
                        .bg(p.accent),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.edit_at(Some(Show::Changes), Place::Beside(id), true, window, cx);
            }));
        let name = "show-editor";
        let mark = editor::glyph(MARK)
            .text_color(p.muted)
            .group_hover(name, move |mark| mark.text_color(p.text));
        let shows = header::frame((name, id), false, p)
            .group(name)
            .debug_selector(move || format!("{name}-{project}-{branch}"))
            .child(mark)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.edit_at(None, Place::Beside(id), true, window, cx);
            }));
        Some([
            header::tip(changes, tip, Some(Box::new(ShowChanges))),
            header::tip(shows, "Editor", Some(Box::new(ShowEditor))),
        ])
    }
}
