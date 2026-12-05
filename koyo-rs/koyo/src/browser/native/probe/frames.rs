//! `fps <ms>`: the frames the app's windows drew over a span, read from GPUI's journal of its
//! foreground work, which records each draw of a window. Reading it asks for no frame of its
//! own, so a window nothing changes in draws none. Only a build with the `profiler` feature
//! keeps the journal (`script/dev-bundle --features profiler`).

use std::future::Future;

use gpui_kit::AsyncApp;

/// The frames each window drew over the next `rest` milliseconds (a second if not given), the
/// busiest window first: how many, how many a second, the longest gap between two of them,
/// the longest draw, and how many the probe's ticks offered meanwhile.
#[cfg(feature = "profiler")]
pub(super) fn fps<'a>(rest: &str, cx: &'a mut AsyncApp) -> impl Future<Output = String> + 'a {
    let span = std::time::Duration::from_millis(rest.trim().parse().unwrap_or(1000));
    journal::fps(span, cx)
}

/// What `fps` answers in a build that keeps no journal.
#[cfg(not(feature = "profiler"))]
pub(super) fn fps(_: &str, _: &mut AsyncApp) -> impl Future<Output = String> {
    std::future::ready("no frames: a build without the `profiler` feature keeps no journal of them".into())
}

#[cfg(feature = "profiler")]
mod journal {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use gpui_kit::AsyncApp;
    use gpui_kit::profiler::journal::{ForegroundEvent, ForegroundJournalEntry};

    /// How often the journal is read while the span runs: before its ring could fill and drop
    /// what was recorded.
    const READ_EVERY: Duration = Duration::from_millis(100);

    /// What one window drew over the span.
    #[derive(Default)]
    struct Window {
        drawn: u32,
        last: Option<Instant>,
        longest_gap: Duration,
        longest_draw: Duration,
    }

    pub(super) async fn fps(span: Duration, cx: &mut AsyncApp) -> String {
        let mut collector = cx.update(|cx| cx.foreground_journal().collector());
        let _ = collector.collect_unseen();
        let began = Instant::now();
        let offered = super::super::ticker::offered();
        let mut windows: HashMap<u64, Window> = HashMap::new();
        let mut lost = 0;
        while began.elapsed() < span {
            cx.background_executor().timer(READ_EVERY.min(span)).await;
            let drained = collector.collect_unseen();
            lost += drained.lost;
            for entry in drained.entries {
                if let ForegroundJournalEntry::Event(ForegroundEvent::Draw(draw)) = entry {
                    let window = windows.entry(draw.window_id.as_u64()).or_default();
                    window.longest_draw = window.longest_draw.max(draw.draw_end.saturating_duration_since(draw.draw_start));
                    if let Some(last) = window.last {
                        window.longest_gap = window.longest_gap.max(draw.draw_end.saturating_duration_since(last));
                    }
                    window.last = Some(draw.draw_end);
                    window.drawn += 1;
                }
            }
        }
        let seconds = began.elapsed().as_secs_f64();
        let offered = super::super::ticker::offered() - offered;
        let mut windows: Vec<(u64, Window)> = windows.into_iter().collect();
        windows.sort_by_key(|(_, window)| std::cmp::Reverse(window.drawn));
        let said: Vec<String> = (windows.iter())
            .map(|(id, window)| {
                format!(
                    "window {id}: {} frames, {:.1} a second, longest gap {} ms, longest draw {} ms",
                    window.drawn,
                    f64::from(window.drawn) / seconds,
                    window.longest_gap.as_millis(),
                    window.longest_draw.as_millis(),
                )
            })
            .collect();
        let frames = if said.is_empty() { format!("no frames in {} ms", span.as_millis()) } else { said.join("; ") };
        format!("{frames}; {offered} offered by the ticks; {lost} entries lost")
    }
}
