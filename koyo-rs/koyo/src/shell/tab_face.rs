//! How a tab shows in a list: its pane's icon, a page's own icon for a browser or the
//! file's for a viewer's, and its title. How a split's panes show is each
//! list's own: chips along the top rail (`top_rail.rs`), halves down the sidebar
//! (`sidebar/rows.rs`).

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, Div, Image, Img, IntoElement, ParentElement as _, SharedString, Styled,
    StyledImage as _, div, img, px,
};

use super::elements::{ellipsized, icon};
use super::file_rows::file_icon;
use crate::model::{Content, Pane, Tab};

/// How round the corners of a page's own icon are, wherever a tab shows it: a row down the
/// sidebar, a tab along the top rail, a pinned page's tile.
const FAVICON_CORNERS: f32 = 2.;

/// A page's own icon, `size` points square, its corners a little rounded, wherever a tab shows
/// it; in grey while the page isn't open (`asleep`).
pub fn favicon(image: Arc<Image>, size: f32, asleep: bool) -> Img {
    img(image).grayscale(asleep).size(px(size)).rounded(px(FAVICON_CORNERS))
}

/// What a pane shows as in a tab: its icon, or its page's own, and its title.
#[derive(Clone)]
pub struct Face {
    /// The pane's.
    pub id: u64,
    pub icon: IconName,
    pub favicon: Option<Arc<Image>>,
    pub title: SharedString,
    /// Whether it's a page that isn't open: closed, or not opened since the window came back.
    /// Its icon shows in grey.
    pub asleep: bool,
}

impl Face {
    pub fn of(pane: &Pane) -> Self {
        Face {
            id: pane.id,
            icon: match &pane.content {
                Content::Viewer(_) => file_icon(&pane.title),
                Content::Editor(_)
                | Content::Chat(_)
                | Content::CliChat(_)
                | Content::Terminal(_)
                | Content::Browser(_)
                | Content::Desktop(_)
                | Content::Device(_)
                | Content::Launcher => pane.kind().icon(),
            },
            favicon: pane.favicon(),
            title: pane.title.clone(),
            asleep: matches!(pane.content, Content::Browser(_)) && pane.view().is_none(),
        }
    }

    /// Its title, cut short to fit.
    pub fn label(&self) -> Div {
        ellipsized(self.title.clone())
    }

    /// Each pane of `tab`, left to right.
    pub fn all(tab: &Tab) -> Vec<Self> {
        tab.panes().into_iter().map(Face::of).collect()
    }

    /// Its icon, `size` points square: the page's own when it has one, its corners a little
    /// rounded, in grey while the page isn't open.
    pub fn icon(&self, size: f32) -> AnyElement {
        match &self.favicon {
            Some(image) => favicon(image.clone(), size, self.asleep).flex_shrink_0().into_any_element(),
            None => icon(self.icon, size).into_any_element(),
        }
    }

    /// Its icon and title as a chip, as each pane of a split shows.
    pub fn chip(&self) -> Div {
        div()
            .h(px(22.))
            .min_w_0()
            .flex()
            .items_center()
            .gap_1p5()
            .rounded(px(5.))
            .child(self.icon(13.))
            .child(self.label().flex_grow(1.))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::assets::IconName;

    use super::Face;
    use crate::model::{Content, NewPane, Pane};

    /// A tab shows the icon of what its pane shows: a viewer's file's own, else its kind's,
    /// whether the file is open yet or waits for the tab to be shown.
    #[test]
    fn a_tab_shows_the_icon_of_what_its_pane_shows() {
        let icon = |pane: Pane| Face::of(&pane).icon;
        let picture = Pane::of_unopened_viewer("/src/app/shot.png".into());
        assert_eq!(icon(picture), IconName::FileImage);
        let editor = Pane::of(Content::Editor(None));
        assert_eq!(icon(editor), IconName::SquareCode);
        let kinds = NewPane::ALL.map(|kind| icon(Pane::new(kind)));
        let icons = [
            IconName::MessageSquare,
            IconName::SquareTerminal,
            IconName::Globe,
            IconName::Bot,
            IconName::Smartphone,
            IconName::Plus,
        ];
        assert_eq!(kinds, icons, "chat, terminal, page, desktop, device, launcher");
    }
}
