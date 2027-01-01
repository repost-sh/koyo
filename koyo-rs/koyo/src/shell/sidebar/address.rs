//! The top of the sidebar while the address bar is in it (`docs/layout.md`,
//! `docs/sidebar.md` 1, 2): back, forward and reload for the page shown, in the window's
//! top row, and the address bar, which says what the pane the person is in shows: a page's
//! address, a terminal's program, a chat's name, the Editor's or a picture's title, or
//! "Settings". Clicked with a page shown, it opens the launcher on the page, as ⌘L does; with no tab open it asks for an
//! address, and a click opens a new page with its address ready to type in; right-clicked, the
//! menu of where the address bar is. It's a field as a search field is: a magnifier at its head,
//! and while a click on it opens the launcher, ⌘L's keys at its end, which give way to the page's
//! buttons as the pointer comes onto it. With the address bar in the page, each page's toolbar has them instead
//! (`Settings::address_in_sidebar`).
//!
//! Both are views of their own, which the shell tells what's shown (`Shell::tell_sidebar_top`).

use gpui_kit::Focusable as _;
use gpui_kit::component::input::Input;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, px,
};

use super::Look;
use crate::cut::Cut;
use crate::shell::shown_page::{PageBack, PageForward, PageReload};
use crate::browser::{BrowserView, Controls};
use crate::launcher::OpenAddress;
use crate::model::{Content, Front, Pane, SettingsTab};
use crate::settings;
use crate::shell::glass::{self, Act, Face, IN_TOP_ROW, Part};
use crate::shell::{Shell, address_bar_menu, with_menu};
use crate::symbol::{Weight, symbol};
use crate::theme::on_mac;

/// What the bar says while it has no address to say: with no tab open, where a click opens a
/// page to type one in, and on a new page's start page.
const ASKS_FOR_ADDRESS: &str = "Search or enter address";

/// The views at the top of the sidebar.
pub struct Top {
    controls: Entity<PageControls>,
    bar: Entity<AddressBar>,
}

/// What the address bar is told is shown.
#[derive(Clone, Default, PartialEq)]
struct Shown {
    /// What the bar says, and whether that's a placeholder, said dimmer.
    said: (SharedString, bool),
    /// The page the bar's click and buttons act on: the shell's `shown_page`.
    page: Option<Entity<BrowserView>>,
    /// Whether a click on the bar gives an address to type: it acts on something
    /// (`Shared::address_target`).
    takes_address: bool,
    /// The pages of the tab shown, whose address field the bar is while one has the keyboard.
    pages: Vec<Entity<BrowserView>>,
}

impl Top {
    pub fn new(cx: &mut App) -> Top {
        Top {
            controls: cx.new(|_| PageControls::default()),
            bar: cx.new(|_| AddressBar::default()),
        }
    }

    /// Back, forward and reload, for the window's top row: the top rail's, or the sidebar's
    /// top row with no rail, shown as strongly as the row (`shown`), the line between back and
    /// forward in the theme's `hairline`. Shown only while the address bar is in the sidebar
    /// (`Settings::address_in_sidebar`).
    pub fn controls(&self, shown: f32, hairline: Hsla, cx: &mut App) -> Entity<PageControls> {
        let faded_out = 1. - shown;
        let was = self.controls.read(cx);
        if (was.faded_out - faded_out).abs() > f32::EPSILON || was.hairline != hairline {
            self.controls.update(cx, |controls, cx| {
                controls.faded_out = faded_out;
                controls.hairline = hairline;
                cx.notify();
            });
        }
        self.controls.clone()
    }

    /// The address bar, for the sidebar's head while the address bar is in the sidebar
    /// (`Settings::address_in_sidebar`).
    pub fn bar(&self) -> Entity<AddressBar> {
        self.bar.clone()
    }

    /// `shown` is what's shown: each view draws again only when what it shows of it changed.
    fn tell(&self, shown: Shown, cx: &mut App) {
        PageControls::set_page(&self.controls, shown.page.clone(), cx);
        AddressBar::set_shown(&self.bar, shown, cx);
    }
}

impl Shell {
    /// Tells the top of the sidebar what's shown while the address bar is in the sidebar; with
    /// it in the page, that nothing is, so it holds no page the page's own toolbar shows.
    pub(crate) fn tell_sidebar_top(&self, cx: &mut App) {
        let shown = if settings::get(cx).address_in_sidebar() {
            let shared = self.shared.read(cx);
            let page = shared.shown_page(self.win);
            Shown {
                said: said(self, page.as_ref(), cx),
                takes_address: shared.address_target(self.win).is_some(),
                page,
                pages: shared.pages_shown(self.win),
            }
        } else {
            Shown::default()
        };
        self.sidebar_top.tell(shown, cx);
    }
}

/// Reload, for the page shown, on a circle of Liquid Glass (`shell/glass.rs`), and back and
/// forward beside it on a capsule of their own, a hairline between them: each greyed out as
/// `AppKit` greys out a button while it can't act for the page, and all of them with no page
/// shown.
#[derive(Default)]
pub struct PageControls {
    page: Option<Entity<BrowserView>>,
    /// What the buttons can do for the page, as it last said.
    controls: Controls,
    /// How far the row they're in has faded out, as it slides away with the sidebar.
    faded_out: f32,
    /// The theme's hairline, which the line between back and forward is drawn in.
    hairline: Hsla,
    _page_changed: Option<Subscription>,
}

/// Back and forward on their capsule: how wide each is. Reload's circle is as wide as it's high.
const PAGE_BUTTON: f32 = 30.;
/// The size of each button's symbol.
const PAGE_GLYPH: f32 = 13.;
/// The hairline between back and forward: how high, and how thick.
const BETWEEN_HIGH: f32 = 14.;
const BETWEEN_THICK: f32 = 1.;
/// How far apart reload's circle and the capsule are.
const APART: f32 = 6.;

/// The button `name`, `width` wide, showing the symbol `glyph`, that does what `act` says.
fn page_button(name: &'static str, width: f32, glyph: &'static str, act: Act) -> Part {
    let face = Face::symbol(&symbol(glyph, PAGE_GLYPH).weight(Weight::Medium));
    Part::button(width, face, act).named(name)
}

impl PageControls {
    /// The buttons of `this` act on `page` from now on; they're updated only when it's another.
    fn set_page(this: &Entity<Self>, page: Option<Entity<BrowserView>>, cx: &mut App) {
        if this.read(cx).page == page {
            return;
        }
        this.update(cx, |this, cx| {
            this._page_changed = (page.as_ref()).map(|page| {
                cx.observe(page, |this, page, cx| {
                    let controls = page.read(cx).controls(cx);
                    this.show(controls, cx);
                })
            });
            let controls = (page.as_ref()).map(|page| page.read(cx).controls(cx));
            this.page = page;
            this.show(controls.unwrap_or_default(), cx);
        });
    }

    fn show(&mut self, controls: Controls, cx: &mut Context<Self>) {
        if controls != self.controls {
            self.controls = controls;
            cx.notify();
        }
    }
}

impl Render for PageControls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let controls = self.controls;
        let faded = 1. - self.faded_out;
        let (glyph, said) = if controls.loading {
            ("xmark", "Stop")
        } else {
            ("arrow.clockwise", "Reload")
        };
        let reload = Act::dispatch(said, PageReload).enabled(controls.reload);
        let reload = vec![page_button("page-reload", IN_TOP_ROW, glyph, reload)];
        let reload = glass::shape("page-reload-glass", IN_TOP_ROW, reload, faded, window, cx);
        let between = div()
            .w(px(BETWEEN_THICK))
            .h(px(BETWEEN_HIGH))
            .bg(self.hairline);
        let back = Act::dispatch("Back", PageBack).enabled(controls.back);
        let forward = Act::dispatch("Forward", PageForward).enabled(controls.forward);
        let history = vec![
            page_button("page-back", PAGE_BUTTON, "chevron.left", back),
            Part::drawn(between),
            page_button("page-forward", PAGE_BUTTON, "chevron.right", forward),
        ];
        let history = glass::shape("page-history", IN_TOP_ROW, history, faded, window, cx);
        div()
            .debug_selector(|| "page-controls".to_owned())
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(APART))
            .child(reload)
            .child(history)
    }
}

/// What the address bar says while `shown` is the page shown (`Shared::shown_page`), and
/// whether that's a placeholder, said dimmer. A page's address is the one kept in the pane
/// showing it, so a page's `DevTools` say their page's.
pub(super) fn said(
    shell: &Shell,
    shown: Option<&Entity<BrowserView>>,
    cx: &App,
) -> (SharedString, bool) {
    let shared = shell.shared.read(cx);
    if let Some(Front::Settings(_)) = shared.workspace.front(shell.win) {
        return (SettingsTab::TITLE.into(), false);
    }
    let Some(tab) = shared.workspace.tab_shown(shell.win) else {
        return (ASKS_FOR_ADDRESS.into(), true);
    };
    let pane = tab.current();
    match &pane.content {
        Content::Browser(browser) => {
            let showing = shown.and_then(|page| shared.workspace.pane(shared.pane_showing(page)?));
            address_said(
                showing
                    .map_or(browser.address(), Pane::address)
                    .unwrap_or_default(),
            )
        }
        Content::Terminal(_)
        | Content::TerminalGroup(_)
        | Content::Chat(_)
        | Content::CliChat(_)
        | Content::Editor(_)
        | Content::Viewer(_)
        | Content::Desktop(_)
        | Content::Device(_) => (pane.title.clone(), false),
        Content::Launcher => (ASKS_FOR_ADDRESS.into(), true),
    }
}

/// What the address bar says of a page at `address`.
fn address_said(address: &str) -> (SharedString, bool) {
    if address.is_empty() {
        (ASKS_FOR_ADDRESS.into(), true)
    } else {
        (host_of(address).into(), false)
    }
}

/// A web address as the Arc browser shows it: its host, less `www.`; anything else as it is.
pub(super) fn host_of(address: &str) -> String {
    crate::history::host(address).unwrap_or_else(|| address.to_owned())
}

/// The address bar. It says what's shown, and with a page shown a click on it is ⌘L: the
/// launcher opens on the page, its address in the field to change (`Shell::open_address`). In a
/// launcher pane a click is ⌘L too, and gives the keyboard to its field; with no tab shown it
/// opens a new page with its address ready to type in. With
/// a tab of another kind shown there's no address, and a click does nothing. While a page's own address field has
/// the keyboard, as a new tab's start page gives it, the bar is that field, the page having no
/// toolbar while the address bar is in the sidebar. Right-clicked while it isn't that field, it
/// opens the menu of where the address bar is.
#[derive(Default)]
pub struct AddressBar {
    shown: Shown,
    /// The keys that open the address, ⌘L, looked up in the keymap once it has them.
    keys: Option<Kbd>,
}

impl AddressBar {
    /// `bar` shows `shown` from now on; it's updated only when that's new.
    fn set_shown(bar: &Entity<Self>, shown: Shown, cx: &mut App) {
        if bar.read(cx).shown != shown {
            bar.update(cx, |bar, cx| {
                bar.shown = shown;
                cx.notify();
            });
        }
    }
}

impl AddressBar {
    /// What the bar shows at its end, `shown` of the way to its page's site buttons from its keys:
    /// the buttons while it isn't edited, over the keys that open it, while it takes an address.
    fn end(
        &mut self,
        (shown, unedited, takes_address): (f32, bool, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = Look::of(cx).p;
        let ends = (self.shown.page.as_ref())
            .filter(|_| unedited)
            .and_then(|page| {
                let pinned = crate::browser::pinned_extensions(page, cx);
                let ink = p.text.opacity(0.7);
                crate::browser::site_buttons(page.read(cx), page, ink, shown, pinned, cx)
            });
        if self.keys.is_none() {
            self.keys = Kbd::global_binding_for_action(&OpenAddress, window);
        }
        let keys = (takes_address && unedited)
            .then(|| self.keys.clone())
            .flatten()
            .map(|keys| {
                div()
                    .debug_selector(|| "sidebar-address-keys".to_owned())
                    .flex_shrink_0()
                    .px(px(4.))
                    .text_xs()
                    .text_color(p.muted)
                    .child(keys.appearance(false))
            });
        match (ends, keys) {
            (Some(ends), Some(keys)) => {
                let keys = (div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_end())
                .opacity(1. - shown)
                .child(keys);
                let both = div().relative().flex_shrink_0().child(ends).child(keys);
                Some(both.into_any_element())
            }
            (Some(ends), None) => Some(ends),
            (None, keys) => keys.map(IntoElement::into_any_element),
        }
    }
}

impl Render for AddressBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Shown {
            said,
            page,
            takes_address,
            pages,
        } = &self.shown;
        let look = Look::of(cx);
        let p = look.p;
        let (text, placeholder) = said.clone();
        let editing = (pages.iter())
            .map(|page| page.read(cx).address_field().clone())
            .find(|field| field.read(cx).focus_handle(cx).is_focused(window));
        let (hovered, hover) = crate::theme::hover::eased(
            "sidebar-address",
            crate::browser::SITE_BUTTONS_FADE,
            window,
            cx,
        );
        let shown = (page.as_ref()).map_or(hovered, |page| {
            crate::browser::site_buttons_shown(page.read(cx), hovered, cx)
        });
        let takes_address = *takes_address;
        let end = self.end((shown, editing.is_none(), takes_address), window, cx);
        div()
            .id("sidebar-address")
            .on_hover(hover)
            .debug_selector(|| "sidebar-address".to_owned())
            .h(px(on_mac(41.)))
            .flex_shrink_0()
            .pl(px(on_mac(12.)))
            .pr(px(on_mac(7.)))
            .gap(px(on_mac(10.)))
            .flex()
            .items_center()
            .rounded(px(10.))
            .bg(look.card)
            .text_size(px(on_mac(17.)))
            .text_color(if placeholder {
                p.muted
            } else {
                p.text.opacity(0.85)
            })
            .child(symbol("magnifyingglass", on_mac(16.)).text_color(p.muted))
            .map(|bar| {
                if let Some(field) = editing {
                    bar.cursor_text().key_context("BrowserAddress").child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(Input::new(&field).appearance(false).small()),
                    )
                } else {
                    let bar = (bar.child(div().min_w_0().flex_1().cut().child(text)))
                        .when(takes_address, |bar| {
                            bar.cursor_text().on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(OpenAddress), cx);
                            })
                        });
                    with_menu(bar, |_, cx| address_bar_menu(cx)).children(end)
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::host_of;
    use crate::settings::{self, AddressBar};
    use crate::test_support::{draw, open_page_view, shell_on};

    /// The sidebar's address bar is told the page shown while the address bar is in the
    /// sidebar, and holds no page while it's in the page, whose own toolbar has it.
    #[gpui_kit::test]
    fn the_sidebars_address_bar_follows_the_page_shown_only_while_it_is_in_the_sidebar(
        cx: &mut TestAppContext,
    ) {
        let (window, shell, root) = shell_on("sidebar-top-follows-address-bar", cx);
        open_page_view(window, &shell, "https://www.example.com/docs", cx);
        let told = |cx: &TestAppContext| {
            cx.read(|cx| {
                let bar = shell.read(cx).sidebar_top.bar();
                let shown = &bar.read(cx).shown;
                (shown.said.0.to_string(), shown.page.is_some())
            })
        };
        let places = [(AddressBar::Sidebar, "example.com"), (AddressBar::Page, "")];
        for (address_bar, said) in places {
            cx.update(|cx| settings::update(cx, |settings| settings.address_bar = address_bar));
            draw(window, cx);
            let page = address_bar == AddressBar::Sidebar;
            let what = format!("the address bar {address_bar:?}");
            assert_eq!(told(cx), (said.to_owned(), page), "{what}");
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_address_shows_as_its_host() {
        assert_eq!(host_of("https://www.example.com/path?q=1"), "example.com");
        assert_eq!(host_of("http://me@localhost:3000/"), "localhost:3000");
        assert_eq!(host_of("about:blank"), "about:blank");
        assert_eq!(
            host_of("file:///Users/me/page.html"),
            "file:///Users/me/page.html"
        );
    }
}
