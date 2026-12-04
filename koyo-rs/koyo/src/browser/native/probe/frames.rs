//! `fps <ms>`: the frames the app's windows drew over a span, read from GPUI's journal of its
//! foreground work, which records each draw of a window and each frame handed to the screen.
//! Reading it asks for no frame of its own, so a window nothing changes in draws none. A frame
//! drawn at once (`gpui_macos::FrameAtOnce`, as the probe's ticks draw them) is presented in
//! Core Animation's transaction, which the journal doesn't count as a presentation of its own,
//! so the draws are the frames.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::AsyncApp;
use gpui_kit::profiler::journal::{
    ForegroundEvent, ForegroundJournalEntry, FrameSkipReason, IntervalBoundary,
};

/// How often the journal is read while the span runs: before its ring could fill and drop
/// what was recorded.
const READ_EVERY: Duration = Duration::from_millis(100);

/// What one window drew over the span.
#[derive(Default)]
struct Window {
    drawn: u32,
    presented: u32,
    last: Option<Instant>,
    longest_gap: Duration,
    longest_draw: Duration,
}

/// The frames each window drew over the next `rest` milliseconds (a second if not given), the
/// busiest window first: how many, how many a second, the longest gap between two of them, the
/// longest draw, and how many the journal saw presented on their own.
pub(super) async fn fps(rest: &str, cx: &mut AsyncApp) -> String {
    let span = Duration::from_millis(rest.trim().parse().unwrap_or(1000));
    let mut collector = cx.update(|cx| cx.foreground_journal().collector());
    let _ = collector.collect_unseen();
    let began = Instant::now();
    let offered = super::ticker::offered();
    let mut windows: HashMap<u64, Window> = HashMap::new();
    let mut lost = 0;
    let mut kinds: HashMap<&'static str, u32> = HashMap::new();
    while began.elapsed() < span {
        cx.background_executor().timer(READ_EVERY.min(span)).await;
        let drained = collector.collect_unseen();
        lost += drained.lost;
        for entry in drained.entries {
            *kinds.entry(kind(&entry)).or_default() += 1;
            take(&mut windows, entry);
        }
    }
    let seconds = began.elapsed().as_secs_f64();
    let offered = super::ticker::offered() - offered;
    let mut windows: Vec<(u64, Window)> = windows.into_iter().collect();
    windows.sort_by_key(|(_, window)| std::cmp::Reverse(window.drawn));
    let said: Vec<String> = windows
        .iter()
        .map(|(id, window)| {
            format!(
                "window {id}: {} frames, {:.1} a second, longest gap {} ms, longest draw {} ms, {} presented",
                window.drawn,
                f64::from(window.drawn) / seconds,
                window.longest_gap.as_millis(),
                window.longest_draw.as_millis(),
                window.presented,
            )
        })
        .collect();
    if said.is_empty() {
        return format!(
            "no frames in {} ms, {offered} offered by the ticks, {lost} entries lost, seen {kinds:?}",
            span.as_millis()
        );
    }
    format!("{}; {offered} offered by the ticks; {lost} entries lost; seen {kinds:?}", said.join("; "))
}

/// What kind of entry `entry` is, for a span that saw no frame.
fn kind(entry: &ForegroundJournalEntry) -> &'static str {
    match entry {
        ForegroundJournalEntry::Event(ForegroundEvent::Draw(_)) => "draw",
        ForegroundJournalEntry::Event(ForegroundEvent::Present(_)) => "present",
        ForegroundJournalEntry::Event(_) => "event",
        ForegroundJournalEntry::Boundary(IntervalBoundary::Presented(_)) => "presented",
        ForegroundJournalEntry::Boundary(IntervalBoundary::FrameSkipped(skipped)) => match skipped.reason {
            FrameSkipReason::NoRenderNeeded => "skipped: nothing changed",
            FrameSkipReason::InactiveFrameRateLimit => "skipped: inactive window's rate",
            FrameSkipReason::ThermalFrameRateLimit => "skipped: thermal rate",
            FrameSkipReason::LowPowerFrameRateLimit => "skipped: low power rate",
        },
        ForegroundJournalEntry::Boundary(_) => "boundary",
        ForegroundJournalEntry::FrameState(_) => "state",
        ForegroundJournalEntry::PlatformSignal(_) => "signal",
        ForegroundJournalEntry::ReentrantFrameSkipped { .. } => "reentrant",
        ForegroundJournalEntry::Discontinuity { .. } => "lost",
    }
}

/// Counts what `entry` says of a window's frames.
fn take(windows: &mut HashMap<u64, Window>, entry: ForegroundJournalEntry) {
    match entry {
        ForegroundJournalEntry::Boundary(IntervalBoundary::Presented(frame)) => {
            windows.entry(frame.presentation.window_id.as_u64()).or_default().presented += 1;
        }
        ForegroundJournalEntry::Event(ForegroundEvent::Draw(draw)) => {
            let window = windows.entry(draw.window_id.as_u64()).or_default();
            let took = draw.draw_end.saturating_duration_since(draw.draw_start);
            window.longest_draw = window.longest_draw.max(took);
            if let Some(last) = window.last {
                let gap = draw.draw_end.saturating_duration_since(last);
                window.longest_gap = window.longest_gap.max(gap);
            }
            window.last = Some(draw.draw_end);
            window.drawn += 1;
        }
        _ => {}
    }
}
