//! What moves across under two fingers on a trackpad, as a pager does: the spaces of the sidebar
//! (`shell/spaces/swipe.rs`) and the pictures of a chat (`chat/view/picture.rs`). It follows the
//! fingers one to one, and gives as a rubber band would where there's nothing past it. Let go, it
//! goes on or back as far as it was pulled and as fast as the fingers went, and a spring takes it
//! there at the speed they had.

use std::time::{Duration, Instant};

use gpui_kit::{ScrollDelta, ScrollEvent, SpringConfig, SpringState, TouchPhase};

/// The spring it settles on: firm, and a little under critical damping, so it slows to rest without
/// bouncing back past it more than a hair.
const SPRING: SpringConfig = SpringConfig::new(220., 27., 1.);
/// How near rest, in points, it's taken to be at rest.
const REST: f32 = 0.5;
/// The longest a frame's step is taken to be, so a stall doesn't throw it.
const LONGEST_FRAME: f32 = 0.05;
/// How far ahead of where the fingers let go it's judged, at the speed they had: a flick that
/// travelled little still goes on.
const PROJECTION: f32 = 0.15;
/// The share of the width it must be judged past to go on to the next, and the most that comes to, in
/// points: fingers travel no further on a trackpad for what's wide.
const SWITCH: f32 = 0.3;
const MOST_TRAVEL: f32 = 80.;
/// How fast it may be thrown, in points a second, so a wild flick stays smooth.
const MOST_SPEED: f32 = 5000.;
/// Fingers held still this long before lifting throw nothing.
const HELD_STILL: Duration = Duration::from_millis(60);
/// How far the fingers move before the gesture is judged across or along.
const DECIDE: f32 = 2.;

/// `travel` past the first or last, as far as a rubber band lets it go: less and less the further
/// it's pulled, never more than `width` gives.
fn rubber(travel: f32, width: f32) -> f32 {
    let pulled = travel.abs() / width;
    travel.signum() * width * (1. - 1. / (pulled * 0.55 + 1.))
}

/// Where what's let go at `offset`, moving at `velocity`, goes: one on (1), one back (-1), or nowhere
/// (0), as far as there's one `back` or `forward`.
fn decide(offset: f32, velocity: f32, width: f32, back: bool, forward: bool) -> isize {
    let judged = offset + velocity * PROJECTION;
    let far = (width * SWITCH).min(MOST_TRAVEL);
    if judged <= -far && forward {
        1
    } else if judged >= far && back {
        -1
    } else {
        0
    }
}

/// Which way the fingers are judged to go.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Across,
    /// Up or down: a scroll of what's under them, which moves nothing across.
    Along,
}

/// Fingers on the trackpad.
struct Fingers {
    travel: f32,
    way: Option<Way>,
    /// When they last moved.
    at: Instant,
}

/// What two fingers did to it.
#[derive(Debug, PartialEq, Eq)]
pub enum Followed {
    Nothing,
    /// They came down, which stops it where it is.
    Began,
    Moved,
    /// They let go of it, for it to go one on (1), one back (-1), or back to rest (0).
    LetGo(isize),
}

/// Where it is, from where it rests, and how fast it goes.
#[derive(Default)]
pub struct Glide {
    /// In points: right of where it rests is more.
    pub offset: f32,
    /// In points a second.
    velocity: f32,
    fingers: Option<Fingers>,
}

impl Glide {
    /// Follows `event` across `width`, with one before it (`back`) and one after (`forward`) or not.
    /// Momentum after the fingers lift moves nothing, as there are no fingers then.
    pub fn follow(
        &mut self,
        event: &ScrollEvent,
        width: f32,
        (back, forward): (bool, bool),
    ) -> Followed {
        let ScrollDelta::Pixels(delta) = event.delta else {
            return Followed::Nothing;
        };
        let now = Instant::now();
        match event.touch_phase {
            TouchPhase::Started => {
                self.velocity = 0.;
                self.fingers = Some(Fingers {
                    travel: self.offset,
                    way: None,
                    at: now,
                });
                Followed::Began
            }
            TouchPhase::Moved => {
                let by = (delta.x.as_f32(), delta.y.as_f32());
                if self.drag(by, now, width, (back, forward)) {
                    Followed::Moved
                } else {
                    Followed::Nothing
                }
            }
            TouchPhase::Cancelled => match self.fingers.take() {
                Some(_) => Followed::LetGo(0),
                None => Followed::Nothing,
            },
            TouchPhase::Ended => match self.fingers.take() {
                Some(fingers) if fingers.way == Some(Way::Across) => {
                    if now.duration_since(fingers.at) > HELD_STILL {
                        self.velocity = 0.;
                    }
                    Followed::LetGo(decide(self.offset, self.velocity, width, back, forward))
                }
                Some(_) if self.offset != 0. => Followed::LetGo(0),
                Some(_) | None => Followed::Nothing,
            },
        }
    }

    /// The fingers moved `dx` across and `dy` along at `now`: whether it followed, which a gesture
    /// that starts along leaves it from.
    fn drag(
        &mut self,
        (dx, dy): (f32, f32),
        now: Instant,
        width: f32,
        (back, forward): (bool, bool),
    ) -> bool {
        let Some(fingers) = self.fingers.as_mut() else {
            return false;
        };
        if fingers.way.is_none() {
            if dx.abs() + dy.abs() < DECIDE {
                return false;
            }
            fingers.way = Some(if dy.abs() > dx.abs() {
                Way::Along
            } else {
                Way::Across
            });
        }
        if fingers.way == Some(Way::Along) {
            return false;
        }
        let dt = now.duration_since(fingers.at).as_secs_f32().max(0.001);
        fingers.travel += dx;
        fingers.at = now;
        let moving = (dx / dt).clamp(-MOST_SPEED, MOST_SPEED);
        self.velocity = 0.6 * moving + 0.4 * self.velocity;
        let travel = fingers.travel;
        let blocked = (travel > 0. && !back) || (travel < 0. && !forward);
        self.offset = if blocked {
            rubber(travel, width)
        } else {
            travel.clamp(-width, width)
        };
        true
    }

    /// Throws it at `velocity`, in points a second.
    pub fn throw(&mut self, velocity: f32) {
        self.velocity = velocity;
    }

    /// Moves it on by the spring toward `goal`, `since` it last moved.
    pub fn spring(&mut self, goal: f32, since: Duration) {
        let at = SpringState {
            position: self.offset,
            velocity: self.velocity,
        };
        let moved = SPRING.step(at, goal, since.as_secs_f32().min(LONGEST_FRAME));
        (self.offset, self.velocity) = (moved.position, moved.velocity);
    }

    /// Whether it's at rest, as near as shows.
    pub fn is_at_rest(&self) -> bool {
        let at = SpringState {
            position: self.offset,
            velocity: self.velocity,
        };
        SPRING.is_settled(at, 0., REST)
    }

    /// Puts it at rest at once.
    pub fn rest(&mut self) {
        (self.offset, self.velocity) = (0., 0.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pull_past_the_last_gives_less_and_less() {
        let width = 260.;
        assert!(rubber(100., width) < 100.);
        assert!(rubber(-100., width) > -100.);
        assert!(rubber(1000., width) < width);
        assert!(rubber(200., width) - rubber(100., width) < rubber(100., width));
    }

    #[test]
    fn a_flick_goes_on_and_a_slow_short_pull_goes_back() {
        let width = 260.;
        assert_eq!(decide(-40., 0., width, true, true), 0);
        assert_eq!(decide(-40., -900., width, true, true), 1);
        assert_eq!(decide(120., 0., width, true, true), -1);
        assert_eq!(decide(-200., -900., width, true, false), 0);
    }

    #[test]
    fn what_is_wide_takes_no_more_travel() {
        let width = 1400.;
        assert_eq!(decide(-90., 0., width, true, true), 1);
        assert_eq!(decide(-20., -450., width, true, true), 1);
        assert_eq!(decide(-40., 0., width, true, true), 0);
    }
}
