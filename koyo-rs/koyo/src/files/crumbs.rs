//! In the header of a viewer's pane, in place of its title, where its file is: its folders
//! from the checkout's root with a chevron between each, then its icon and its name, so a file
//! far down the tree is placed at a glance. A drawing's text is a click away, in the Editor.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    px,
};

use super::pane::{ViewerPane, WantsText};
use crate::projects::display_path;
use crate::shell::{ellipsized, file_icon, file_name, icon};
use crate::theme::header::Part;
use crate::theme::{self, Palette};

/// The names of the folders of the file at `path`, `relative` to the checkout, then the file's.
/// Outside the checkout, its whole folder, then the file.
fn crumbs(path: &Path, relative: Option<&str>) -> Vec<SharedString> {
    let mut crumbs: Vec<SharedString> = Vec::new();
    if let Some(relative) = relative {
        let mut from = 0;
        for (at, _) in relative.match_indices('/') {
            crumbs.push(relative[from..at].to_owned().into());
            from = at + 1;
        }
    } else if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        crumbs.push(display_path(folder).into());
    }
    crumbs.push(file_name(path).into());
    crumbs
}

/// The crumbs of the viewer's pane being made, as its pane's header draws them.
pub(super) fn part(cx: &mut Context<ViewerPane>) -> Entity<Part<ViewerPane>> {
    let pane = cx.weak_entity();
    cx.new(|_| Part::new(pane, ViewerPane::crumbs))
}

impl ViewerPane {
    /// What its pane's header shows in place of its title: where it is, then, for a drawing,
    /// what opens its text. Narrow, the folders give way, cut short; the file's name never
    /// does.
    fn crumbs(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::palette(cx);
        let crumbs = crumbs(&self.path, self.relative.as_deref());
        let (last, in_checkout) = (crumbs.len() - 1, self.relative.is_some());
        let mut bar = div()
            .size_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .overflow_hidden();
        for (index, label) in crumbs.into_iter().enumerate() {
            if index > 0 {
                bar = bar.child(icon(IconName::ChevronRight, 12.).flex_shrink_0());
            }
            let piece = div()
                .flex()
                .items_center()
                .gap_1()
                .debug_selector(move || format!("crumb-{index}"));
            let piece = if index == last {
                let file = icon(file_icon(&label), 14.).text_color(p.muted);
                piece
                    .flex_shrink_0()
                    .text_color(p.text)
                    .child(file)
                    .child(label)
            } else if in_checkout {
                piece.min_w_0().child(ellipsized(label))
            } else {
                let folder = div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .child(label);
                piece.min_w_0().child(folder)
            };
            bar = bar.child(piece);
        }
        if crate::viewer::has_text(&self.path) {
            bar = bar.child(div().flex_1()).child(text_button(p, cx));
        }
        bar.into_any_element()
    }
}

/// What opens a drawing's text in the Editor.
fn text_button(p: Palette, cx: &mut Context<ViewerPane>) -> Div {
    let button = div()
        .id("show-text")
        .px_1p5()
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|style| style.text_color(p.text))
        .debug_selector(|| "show-text".to_owned())
        .child("Source")
        .on_click(cx.listener(|_, _, _, cx| cx.emit(WantsText)));
    div().flex().flex_shrink_0().child(button)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::crumbs;

    #[test]
    fn the_crumbs_are_the_folders_as_the_checkout_names_them_then_the_file() {
        let deep = crumbs(Path::new("/r/src/nested/deep.rs"), Some("src/nested/deep.rs"));
        assert_eq!(deep, ["src", "nested", "deep.rs"]);
        let top = crumbs(Path::new("/r/README.md"), Some("README.md"));
        assert_eq!(top, ["README.md"]);
        assert_eq!(crumbs(Path::new("/opt/x/lib.rs"), None), ["/opt/x", "lib.rs"]);
    }
}
