//! What a person scrolling a chat does: the pill back to the end shows once they've been away
//! from it a moment, and the older runs are asked for as the top gets near.

use std::time::Duration;

use gpui_kit::Context;

use super::ChatView;

/// How long after leaving the end the pill back to it shows, so a nudge doesn't flash it.
const PILL_DELAY: Duration = Duration::from_millis(150);
/// How many rows from the top the next older runs are asked for, so they're there when reached.
const NEAR_TOP: usize = 10;

impl ChatView {
    /// A person scrolled: the pill follows, and older runs come as the top gets near.
    pub(super) fn scrolled(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.showing() else {
            return;
        };
        let scroller = shown.scroller.read(cx);
        let up = scroller.is_scrolled_up();
        let near_top = scroller.logical_scroll_top().item_ix < NEAR_TOP;
        if !up {
            self.showing_pill = None;
            if self.pill {
                self.pill = false;
                cx.notify();
            }
        } else if self.showing_pill.is_none() {
            self.showing_pill = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PILL_DELAY).await;
                this.update(cx, |this, cx| {
                    this.pill = true;
                    cx.notify();
                })
                .ok();
            }));
        }
        if up && near_top {
            self.fetch_older(cx);
        }
        self.reveal(cx);
        self.float(cx);
    }

    /// Asks for the runs before the oldest held, once at a time.
    fn fetch_older(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.last_mut().filter(|shown| shown.can_fetch_older) else {
            return;
        };
        let thread = shown.thread.clone();
        let opened = thread.read(cx);
        let Some(oldest) = opened.replica().and_then(|replica| replica.runs.first()) else {
            return;
        };
        let page = (self.chats.read(cx)).history(
            opened.id(),
            Some(oldest.id.clone()),
            super::super::HISTORY_PAGE as u32,
            cx,
        );
        shown.can_fetch_older = false;
        cx.spawn(async move |this, cx| {
            let page = page.await;
            this.update(cx, |this, cx| {
                let more = match page {
                    Ok(page) => {
                        let more = page.runs.len() == super::super::HISTORY_PAGE;
                        thread.update(cx, |thread, cx| thread.prepend(page, cx));
                        more
                    }
                    Err(error) => {
                        log::warn!("older runs of a chat: {error}");
                        true
                    }
                };
                if let Some(shown) = this.shown.iter_mut().find(|shown| shown.thread == thread) {
                    shown.can_fetch_older = more;
                }
            })
            .ok();
        })
        .detach();
    }
}
