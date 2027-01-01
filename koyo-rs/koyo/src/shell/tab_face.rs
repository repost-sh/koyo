//! How a tab shows in a list: its pane's icon, a page's own icon for a browser or the
//! file's for a viewer's, and its title, then quietly how its worktree's host's link stands
//! while it isn't online, as the worktree's row says it (`docs/hosts.md` 6.1). How a split's
//! panes show is each list's own: chips along the top rail (`top_rail.rs`), halves down the
//! sidebar (`sidebar/rows.rs`).

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, Div, InteractiveElement as _, Image, Img, IntoElement, ParentElement as _, SharedString, Styled,
    StyledImage as _, div, img, px,
};

use super::elements::{cut_to_fit, gap_before, icon, kept, link_said};
use super::file_rows::file_icon;
use crate::checklist::Line;
use crate::model::{Content, Pane, PaneKind, Tab};
use crate::theme::Palette;

/// How round the corners of a page's own icon are, wherever a tab shows it: a row down the
/// sidebar, a tab along the top rail, a pinned page's tile.
const FAVICON_CORNERS: f32 = 2.;

/// A page's own icon, `size` points square, its corners a little rounded, wherever a tab shows
/// it; in grey while the page isn't open (`asleep`).
pub fn favicon(image: Arc<Image>, size: f32, asleep: bool) -> Img {
    img(image).grayscale(asleep).size(px(size)).rounded(px(FAVICON_CORNERS))
}

/// What a pane shows as in a tab: its icon, or its page's own, its title, and how its worktree's
/// host's link stands.
#[derive(Clone)]
pub struct Face {
    /// The pane's.
    pub id: u64,
    /// What the pane shows, which its badge down the sidebar says: a terminal's prompt, a chat's
    /// agent's mark on white, or its icon (`sidebar/badge.rs`).
    pub kind: PaneKind,
    pub icon: IconName,
    pub favicon: Option<Arc<Image>>,
    /// The same icon for a light surface, as a chat's white badge in the sidebar is even on a
    /// dark theme (`sidebar/badge.rs`).
    pub light_favicon: Option<Arc<Image>>,
    pub title: SharedString,
    /// Whether it's a page that isn't open: closed, or not opened since the window came back.
    /// Its icon shows in grey.
    pub asleep: bool,
    /// How its worktree's host's link stands while it isn't online, in the words the worktree's
    /// row says after its branch (`Hosts::on_row`): none on this machine, and none for a page,
    /// which is no worktree's.
    pub link: Option<Line>,
}

impl Face {
    /// `pane` as it shows in a tab, saying `link` after its title: how its worktree's host's
    /// link stands (`Hosts::on_row`), none for a page, which is no worktree's.
    pub fn of(pane: &Pane, link: Option<&Line>, dark: bool) -> Self {
        Face {
            id: pane.id,
            kind: pane.kind(),
            icon: match &pane.content {
                Content::Viewer(_) => file_icon(&pane.title),
                Content::Editor(_)
                | Content::Chat(_)
                | Content::CliChat(_)
                | Content::Terminal(_)
                | Content::TerminalGroup(_)
                | Content::Browser(_)
                | Content::Desktop(_)
                | Content::Device(_)
                | Content::Launcher => pane.kind().icon(),
            },
            favicon: pane.favicon_on(dark),
            light_favicon: pane.favicon(),
            title: pane.title.clone(),
            asleep: matches!(pane.content, Content::Browser(_)) && pane.view().is_none(),
            link: link.cloned(),
        }
    }

    /// Its title, cut short to fit; then how its worktree's host's link stands, while it isn't
    /// online, as quietly as the worktree's row says it after its branch, known as
    /// `{place}-link-{id}` where it's drawn. Short of room, the link gives way before the title.
    pub fn label(&self, place: &'static str, p: Palette) -> Div {
        let title = cut_to_fit(self.title.clone());
        let Some(link) = &self.link else {
            return title;
        };
        let id = self.id;
        let link = gap_before(link_said(link, p)).debug_selector(move || format!("{place}-link-{id}"));
        (div().min_w_0().flex().items_center())
            .child(kept(title))
            .child(link)
    }

    /// Each pane of `tab`, left to right, saying `link` (`of`).
    pub fn all(tab: &Tab, link: Option<&Line>, dark: bool) -> Vec<Self> {
        (tab.panes().into_iter())
            .map(|pane| Face::of(pane, link, dark))
            .collect()
    }

    /// Its icon, `size` points square: the page's own when it has one, its corners a little
    /// rounded, in grey while the page isn't open.
    pub fn icon(&self, size: f32) -> AnyElement {
        match &self.favicon {
            Some(image) => favicon(image.clone(), size, self.asleep).flex_shrink_0().into_any_element(),
            None => icon(self.icon, size).into_any_element(),
        }
    }

    /// Its glyph down the sidebar, `size` points: the page's own icon when it has one, as `icon`
    /// shows it, or the Apple symbol of what it shows (`PaneKind::symbol`).
    pub fn glyph(&self, size: f32) -> AnyElement {
        self.glyph_from(self.favicon.as_ref(), size)
    }

    /// Its glyph on a light surface, `size` points: a chat's white badge down the sidebar, which
    /// stays white even on a dark theme (`sidebar/badge.rs`).
    pub fn light_glyph(&self, size: f32) -> AnyElement {
        self.glyph_from(self.light_favicon.as_ref(), size)
    }

    fn glyph_from(&self, image: Option<&Arc<Image>>, size: f32) -> AnyElement {
        match image {
            Some(image) => favicon(image.clone(), size, self.asleep).flex_shrink_0().into_any_element(),
            None => crate::symbol::symbol(self.kind.symbol(), size).into_any_element(),
        }
    }

    /// Its icon and title as a chip, as each pane of a split shows, its link known as
    /// `{place}-link-{id}` (`label`).
    pub fn chip(&self, place: &'static str, p: Palette) -> Div {
        div()
            .h(px(22.))
            .min_w_0()
            .flex()
            .items_center()
            .gap_1p5()
            .rounded(px(5.))
            .child(self.icon(13.))
            .child(self.label(place, p).flex_grow(1.))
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
        let icon = |pane: Pane| Face::of(&pane, None, false).icon;
        let picture = Pane::of_unopened_viewer("/src/app/shot.png".into());
        assert_eq!(icon(picture), IconName::FileImage);
        let editor = Pane::of(Content::Editor(None));
        assert_eq!(icon(editor), IconName::SquareCode);
        let kinds = NewPane::ALL.map(|kind| match Pane::new(kind) {
            Some(pane) => icon(pane),
            None => icon(crate::test_support::terminal_pane("term_1")),
        });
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

    /// A chat's sidebar badge stays white on a dark theme, so its face carries the light-surface
    /// mark beside the theme's own.
    #[test]
    fn a_dark_chat_face_keeps_the_light_surface_mark_for_white_badges() {
        let pane = Pane::of(Content::Chat(crate::model::ChatPane {
            thread: None,
            provider: crate::providers::GROK.to_owned(),
        }));
        let dark = Face::of(&pane, None, true);
        let light = Face::of(&pane, None, false);
        assert_eq!(dark.light_favicon, light.favicon);
        assert_ne!(dark.favicon, dark.light_favicon);
    }
}
