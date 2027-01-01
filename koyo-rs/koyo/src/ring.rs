//! A ring that fills as a share does: how full a chat's conversation is (`chat/composer`), and
//! how much of an account's week is used (`accounts`).

use gpui_kit::{Styled as _, Svg, px, svg};

/// How long a ring's stroke goes all the way around: its radius, by 2π.
const RING_LENGTH: f32 = 56.55;
/// Circumference and 250-degree sweep of [`usage_gauge`]'s arc (`r = 8.6`).
const GAUGE_CIRCUMFERENCE: f32 = 54.04;
const GAUGE_SWEEP: f32 = 37.52;
const GAUGE_START_DEG: f32 = 145.;
const GAUGE_SWEEP_DEG: f32 = 250.;

/// A ring `percent` full, in the color it's given. A sprite, the same one until that changes: the
/// kit's ring is a path, and a path in view has every frame of a streaming answer draw the window
/// over to antialias it. An empty ring is its track alone: a dash of no length can't be stroked.
pub fn ring(percent: u8) -> Svg {
    let filled = RING_LENGTH * f32::from(percent.min(100)) / 100.;
    let arc = if percent == 0 {
        String::new()
    } else {
        format!(
            r#"<circle cx="12" cy="12.5" r="9" stroke-dasharray="{filled} {RING_LENGTH}" transform="rotate(-90 12 12.5)"/>"#
        )
    };
    let drawn = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="3"><circle cx="12" cy="12.5" r="9" opacity="0.3"/>{arc}</svg>"#
    );
    svg().data(drawn.as_bytes()).size(px(20.)).flex_shrink_0()
}

/// An open-bottom 250-degree usage gauge icon filled to `percent` with its needle pointing at the
/// current reading, matching iOS's `UsageGauge`.
pub fn usage_gauge(percent: u8) -> Svg {
    let share = f32::from(percent.min(100)) / 100.;
    let filled = GAUGE_SWEEP * share;
    let arc = if percent == 0 {
        String::new()
    } else {
        format!(
            r#"<circle cx="12" cy="12.5" r="8.6" stroke-dasharray="{filled:.2} {GAUGE_CIRCUMFERENCE}" transform="rotate({GAUGE_START_DEG} 12 12.5)"/>"#
        )
    };
    let rad = (GAUGE_START_DEG + GAUGE_SWEEP_DEG * share).to_radians();
    let tip_x = 12. + 5.6 * rad.cos();
    let tip_y = 12.5 + 5.6 * rad.sin();
    let drawn = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.3" stroke-linecap="round"><circle cx="12" cy="12.5" r="8.6" stroke-dasharray="{GAUGE_SWEEP} {GAUGE_CIRCUMFERENCE}" transform="rotate({GAUGE_START_DEG} 12 12.5)" opacity="0.28"/>{arc}<line x1="12" y1="12.5" x2="{tip_x:.2}" y2="{tip_y:.2}" stroke-width="2.1"/><circle cx="12" cy="12.5" r="1.8" fill="black" stroke="none"/></svg>"#
    );
    svg().data(drawn.as_bytes()).size(px(17.)).flex_shrink_0()
}
