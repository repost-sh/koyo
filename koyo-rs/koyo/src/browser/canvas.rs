//! The colour a page's canvas is painted, which the app paints behind the page (`page.rs`), so
//! nothing of another colour shows round it while it loads or resizes. A page is drawn by Chromium
//! in its own layers, which the app can't read, so the page says it: as it first shows and
//! whenever something that could change it happens, only when it changed, and never while it's
//! hidden (the host's `canvas.rs`). The app asks nothing and wakes for nothing.

use gpui_kit::{Context, Hsla};

use super::view::BrowserView;

impl BrowserView {
    /// The page said the colour of its canvas, as red, green and blue: kept, and the view drawn
    /// again, only if it changed.
    pub(super) fn painted(&mut self, canvas: crate::gradient::Rgb, cx: &mut Context<Self>) {
        let canvas = Hsla::from(crate::gradient::rgba(canvas, 1.));
        if self.canvas != Some(canvas) {
            self.canvas = Some(canvas);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{AppContext as _, Hsla, TestAppContext, px, rgb, size};
    use koyo_browser_ipc::{AppRequest, HostEvent};

    use crate::browser::BrowserView;
    use crate::browser::host::fake::FakeHost;
    use crate::budget::{Built, built_after, ratchet, within};
    use crate::test_support::{draw, in_window, open_page_view, shell_on};

    /// The canvas is the colour the page names.
    #[gpui_kit::test]
    fn the_canvas_is_the_colour_the_page_names(cx: &mut TestAppContext) {
        let (window, shell, _) = shell_on("canvas-named", cx);
        let view = open_page_view(window, &shell, "https://example.com/", cx);
        view.update(cx, |view, cx| view.painted([18, 18, 18], cx));
        let canvas = view.read_with(cx, |view, _| view.canvas);
        assert_eq!(canvas, Some(Hsla::from(rgb(0x0012_1212))));
    }

    /// A page whose canvas turns dark from light, as it says when it changes, builds its view
    /// again, which paints it behind the page; one that says the same colour again doesn't.
    #[gpui_kit::test]
    fn a_canvas_turning_dark_builds_its_view_again(cx: &mut TestAppContext) {
        let (window, shell, _) = shell_on("budget-canvas", cx);
        let view = open_page_view(window, &shell, "https://example.com/", cx);
        let painted = |canvas: [u8; 3]| {
            let view = view.clone();
            move |cx: &mut TestAppContext| {
                view.update(cx, |view, cx| view.painted(canvas, cx));
            }
        };
        built_after(window, cx, painted([255; 3]));

        let held = Built {
            shell: 0,
            views: 3,
            frames: 1,
        };
        ratchet(built_after(window, cx, painted([255; 3])), Built::default(), "the same canvas again");
        within(built_after(window, cx, painted([0; 3])), held, "a canvas turned dark");
    }

    /// A page drawn and left alone costs the engine nothing for its canvas: the app asks it
    /// nothing for it, however long the page is shown; the canvas the host says is the page's.
    /// It's asked once for its picture, a while after it came into sight (`stand_in.rs`), and
    /// never again while nothing changes.
    #[gpui_kit::test]
    fn a_drawn_page_left_alone_is_asked_nothing(cx: &mut TestAppContext) {
        cx.update(crate::test_support::init);
        let host = FakeHost::serve("canvas-asked-once", cx);
        let (window, view) = in_window(size(px(800.), px(600.)), cx, |window, cx| {
            cx.new(|cx| BrowserView::new("https://a.example/".into(), Some(&crate::place::Seat::here("/work/app").stand_in_key()), window, cx))
        });
        draw(window, cx);
        assert!(view.read_with(cx, |view, _| view.drawn()), "the page is drawn");
        let pane = view.read_with(cx, |view, _| view.pane);
        host.says(HostEvent::Canvas { pane, canvas: [0; 3] }, cx);
        cx.executor().advance_clock(Duration::from_secs(10));
        let asked: Vec<_> = (host.asked(cx).into_iter())
            .filter_map(|request| match request {
                AppRequest::Cdp { method, .. } => Some(method),
                _ => None,
            })
            .collect();
        assert_eq!(asked, ["Page.captureScreenshot"], "ten seconds of a page shown, asked {asked:?}");
        let canvas = view.read_with(cx, |view, _| view.canvas);
        assert_eq!(canvas, Some(Hsla::from(rgb(0))), "the canvas is the colour the host said");
    }
}
