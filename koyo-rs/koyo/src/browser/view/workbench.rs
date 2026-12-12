//! The Editor's workbench as a page: opened directly at its workbench address in the app's own
//! colour with its server's cookie set on the profile beforehand (`AppRequest::Own`), so nothing
//! of a web page shows before it and no blank page or `DevTools` round-trip stands in the way;
//! open though no pane draws it yet, when it's asked to show something out of sight.

use std::time::Duration;

use gpui_kit::{Context, Hsla, Rgba, Window};
use koyo_browser_ipc::{AppRequest, OwnCookie};

use super::kind::Workbench;
use super::{BrowserView, Kind};
use crate::browser::profiles;
use crate::theme;

/// How long the workbench stays on screen for the engine once it's asked to show something
/// out of sight: long enough to load and do it.
const WORKS_FOR: Duration = Duration::from_secs(30);

impl BrowserView {
    /// The Editor's workbench. Inside it its shortcuts come before Koyo's: its page is
    /// offered every key first (`keyboard::page_hears_first`).
    /// The owner's choice, 2026-12-12: ⌘ and ⌃ keys too, the ones the menu bar has a key for.
    pub fn editor(workbench: Workbench, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url = workbench.url.clone();
        let view = Self::with_kind(None, url, Kind::Editor(workbench), window, cx);
        crate::keyboard::page_hears_first(view.pane);
        view
    }

    /// What opens the workbench's page in the host: directly at its workbench URL, in its own
    /// profile, with the app's card colour and server cookie sent just before.
    pub(super) fn open_workbench(
        &self,
        viewport: koyo_browser_ipc::Viewport,
        cx: &mut Context<Self>,
    ) -> Option<AppRequest> {
        let Kind::Editor(workbench) = &self.kind else {
            return None;
        };
        let pane = self.pane;
        let base = argb(theme::palette(cx).floating());
        let cookie = OwnCookie {
            url: workbench.server.clone(),
            name: workbench.cookie.name.to_owned(),
            value: workbench.cookie.value.clone(),
        };
        let url = workbench.url.clone();
        self.send(AppRequest::Own { pane, base, cookie: Some(cookie) }, cx);
        Some(AppRequest::Open {
            pane,
            url,
            viewport,
            profile: profiles::EDITOR.to_owned(),
        })
    }

    /// Opens the workbench in the host though no pane has drawn it, at the size a pane assumes
    /// before it's drawn, and keeps it on screen for the engine a while: it's asked to show
    /// something while its tab is out of sight, which a page nobody draws wouldn't get to.
    pub(crate) fn work_out_of_sight(&mut self, cx: &mut Context<Self>) {
        self.app_uses(WORKS_FOR, cx);
        if self.viewport.is_none() {
            let viewport = self.undrawn_viewport();
            self.viewport_changed(viewport, cx);
        }
    }
}

/// `colour` as `0xAARRGGBB`.
fn argb(colour: Hsla) -> u32 {
    let Rgba { r, g, b, a } = colour.into();
    let byte = |part: f32| (part.clamp(0., 1.) * 255.).round() as u32;
    (byte(a) << 24) | (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, TestAppContext, px, size};
    use koyo_browser_ipc::{AppRequest, OwnCookie, PageState};

    use super::*;
    use crate::browser::{Cookie, FakeHost};
    use crate::test_support::in_window;

    #[test]
    fn a_colour_is_told_the_host_as_its_bytes_alpha_first() {
        assert_eq!(argb(theme::gray(0.1, 1.)), 0xFF1A_1A1A);
        assert_eq!(argb(theme::gray(1., 1.)), 0xFFFF_FFFF);
    }

    #[gpui_kit::test]
    fn an_editor_opens_directly_at_its_workbench_with_its_cookie_and_ignores_title_churn(
        cx: &mut TestAppContext,
    ) {
        cx.update(crate::test_support::init);
        let host = FakeHost::serve("workbench-direct-open", cx);
        let workbench = Workbench {
            url: "http://127.0.0.1:6274/?folder=%2Fwork%2Fapp".into(),
            server: "http://127.0.0.1:6274/".into(),
            cookie: Cookie {
                name: "code-server-session",
                value: "secret".into(),
            },
        };
        let (_, view) = in_window(size(px(800.), px(600.)), cx, |window, cx| {
            cx.new(|cx| BrowserView::editor(workbench.clone(), window, cx))
        });
        view.update(cx, BrowserView::work_out_of_sight);
        let asked = host.asked(cx);
        let pane = cx.read(|cx| view.read(cx).page_id());
        let expected_cookie = OwnCookie {
            url: workbench.server,
            name: "code-server-session".into(),
            value: "secret".into(),
        };
        assert!(
            asked.iter().any(|req| matches!(
                req,
                AppRequest::Own { pane: p, cookie: Some(cookie), .. }
                    if *p == pane && *cookie == expected_cookie
            )),
            "sent Own with cookie: {asked:?}"
        );
        assert!(
            asked.iter().any(|req| matches!(
                req,
                AppRequest::Open { pane: p, url, profile, .. }
                    if *p == pane && *url == workbench.url && profile == profiles::EDITOR
            )),
            "opened directly at the workbench URL: {asked:?}"
        );
        assert!(
            !asked.iter().any(|req| matches!(req, AppRequest::Cdp { .. })),
            "no CDP round-trip to sign in: {asked:?}"
        );

        let initial = PageState {
            url: workbench.url.clone(),
            title: "main.rs".into(),
            loading: false,
            ..PageState::default()
        };
        view.update(cx, |view, cx| view.page_changed(initial, cx));
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        let _ = host.asked(cx);

        let edited = PageState {
            url: workbench.url,
            title: "● main.rs".into(),
            loading: false,
            ..PageState::default()
        };
        view.update(cx, |view, cx| view.page_changed(edited, cx));
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        let after = host.asked(cx);
        assert!(
            !after.iter().any(|req| matches!(req, AppRequest::Cdp { .. })),
            "title changes in the Editor trigger no screenshot: {after:?}"
        );
    }
}
