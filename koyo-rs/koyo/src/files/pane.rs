//! A picture, a drawing or a PDF open in a workspace tab, or in a pane of one: its viewer, which
//! reads the file again as its checkout says it's written, and over it, in its pane's header in
//! place of its title, where the file is (`crumbs.rs`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{
    AnyView, App, Context, Entity, EventEmitter, Focusable as _, IntoElement,
    ParentElement as _, Render, StyleRefinement, Styled as _, Subscription, Window, div,
};

use super::crumbs;
use crate::checkout::{Checkout, Written};
use crate::theme::header::Part;
use crate::viewer::Viewer;

pub struct ViewerPane {
    /// Its absolute path.
    pub path: PathBuf,
    /// Its path relative to the checkout it's in; `None` for a file outside the checkout.
    pub relative: Option<Arc<str>>,
    viewer: Entity<Viewer>,
    /// Where it is, drawn in its pane's header in place of its title.
    header: Entity<Part<ViewerPane>>,
    /// Has the viewer read the file again as its checkout says it's written.
    _rereads: Option<Subscription>,
}

/// A drawing's text was asked for over its viewer: the Editor opens the file.
#[derive(Debug)]
pub struct WantsText;

impl EventEmitter<WantsText> for ViewerPane {}

impl ViewerPane {
    /// The file at `path` on `checkout`, if it's in one, shown by `viewer`.
    pub fn new(
        path: PathBuf,
        viewer: Entity<Viewer>,
        checkout: Option<&Entity<Checkout>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let relative = checkout.and_then(|checkout| {
            let root = checkout.read(cx).root();
            Some(Arc::from(path.strip_prefix(root).ok()?.to_str()?))
        });
        let _rereads = (checkout.zip(relative.clone())).map(|(checkout, relative)| {
            cx.subscribe(checkout, move |pane, _, written: &Written, cx| {
                if written.covers(&relative) {
                    pane.viewer.update(cx, Viewer::reread);
                }
            })
        });
        ViewerPane {
            path,
            relative,
            viewer,
            header: crumbs::part(cx),
            _rereads,
        }
    }

    /// What shows the file.
    pub fn viewer(&self) -> &Entity<Viewer> {
        &self.viewer
    }

    /// What its pane's header shows in place of its title.
    pub fn header(&self) -> AnyView {
        self.header.clone().into()
    }

    /// Its file's name, as its tab shows it.
    pub fn name(&self) -> String {
        Self::name_of(&self.path)
    }

    /// The name of the file at `path`, as a viewer's tab shows it.
    pub fn name_of(path: &Path) -> String {
        crate::shell::file_name(path)
    }

    /// Gives the keyboard to the viewer.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        let focus = self.viewer.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }
}

impl Render for ViewerPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let style = StyleRefinement::default().flex_1().min_w_0().min_h_0();
        let viewer = AnyView::from(self.viewer.clone()).cached(style);
        div()
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(viewer)
    }
}
