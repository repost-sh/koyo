//! Moving between spaces (`docs/sidebar.md` 4), as a pager on a trackpad moves: two fingers
//! drag the space sideways, one to one, and it fades a little as it goes; at the first or last
//! space it gives, as a rubber band would. Let go, a spring takes it from there at the speed the
//! fingers had, so a flick goes on to the next space and a slow pull settles back. Going on, the
//! space carries on out and the next comes in from the other side in the same motion, slowing
//! to rest. A click on a space's mark, ⌥⇧← and ⌥⇧→, and ⌥← and ⌥→ past a space's first or last
//! project, move the same way, so a switch always looks the same; with reduced motion, it's at
//! once, the fingers let go included. The top rail's pieces of the space move with it
//! ([`Shell::carry`], `docs/layout.md`).

use std::time::Instant;

use gpui_kit::{Context, ScrollEvent, Styled, Window, px};

use crate::glide::{Followed, Glide};
use crate::place::Key;
use crate::settings;
use crate::shell::Shell;

/// How much of its strength a space loses pulled half the sidebar's width away.
const FADE: f32 = 0.85;
/// How fast the keys throw the space toward a side with no space, or no project, past it, in
/// points a second: the spring takes it out a dozen points or so and back, as a rubber band
/// gives.
const NUDGE: f32 = 500.;

/// The spring settling the space, once the fingers lift or a mark's clicked.
struct Settling {
    /// The space it goes on to, by its id, so the spaces reordered on the way it's still that
    /// one, until it's half-way out and that one's shown; none to rest.
    goal: Option<u64>,
    /// The project ⌥← or ⌥→ is on its way to in the space at `goal`: shown once that space comes
    /// in.
    project: Option<Key>,
    /// When it last moved.
    at: Instant,
}

/// Where the space is, from where it rests, and what moves it.
#[derive(Default)]
pub struct Swipe {
    pub glide: Glide,
    settling: Option<Settling>,
}

impl Swipe {
    /// Whether a spring transition between spaces is currently in flight.
    pub(in crate::shell) fn is_settling(&self) -> bool {
        self.settling.is_some()
    }

    /// How strongly the space shows, as far as it's pulled from where it rests out of `width`.
    fn opacity(&self, width: f32) -> f32 {
        1. - (self.glide.offset.abs() / (width / 2.)).min(1.) * FADE
    }
}

/// Whether there's a space before the one shown, and one after.
fn neighbours(cx: &gpui_kit::App) -> (bool, bool) {
    let settings = settings::get(cx);
    (
        settings.space > 0,
        settings.space + 1 < settings.spaces.len(),
    )
}

impl Shell {
    /// `piece`, which is the space's, where the swipe has the sidebar's space: as far across as
    /// it's pulled, fading as it goes. The sidebar's space moves so, and the top rail's pieces of
    /// it with it, on the one spring, following the same fingers.
    pub(in crate::shell) fn carry<E: Styled>(&self, piece: E, cx: &gpui_kit::App) -> E {
        let width = self.sidebar_width(cx);
        piece
            .relative()
            .left(px(self.swipe.glide.offset))
            .opacity(self.swipe.opacity(width))
    }

    /// What two fingers do over the sidebar.
    pub(crate) fn swipe(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let width = self.sidebar_width(cx);
        match self.swipe.glide.follow(event, width, neighbours(cx)) {
            Followed::Nothing => {}
            Followed::Began => self.swipe.settling = None,
            Followed::Moved => cx.notify(),
            Followed::LetGo(0) => self.settle(None, cx),
            Followed::LetGo(step) => {
                let to = settings::get(cx).space.saturating_add_signed(step);
                self.settle(Some(to), cx);
            }
        }
    }

    /// Moves to the space at `index` as a swipe would, the space carrying on out and it coming in
    /// from the other side; at once with reduced motion. The space shown, on its way out to
    /// another, comes back to rest.
    pub fn slide_to_space(&mut self, index: usize, cx: &mut Context<Self>) {
        let shown = settings::get(cx).space;
        if index == shown {
            if self.swipe.settling.is_some() {
                self.settle(None, cx);
            }
            return;
        }
        self.settle(Some(index), cx);
    }

    /// Shows the space a `step` to the left (-1) or to the right (1), as ⌥⇧← and ⌥⇧→ do: on
    /// from the space a switch is already on its way to, so pressed again it goes one further.
    /// Past the first or last space there's none, and as with a swipe the space gives a little
    /// and settles back; it doesn't wrap round.
    pub(in crate::shell) fn step_space(&mut self, step: isize, cx: &mut Context<Self>) {
        let settings = settings::get(cx);
        let heading = self.heading(cx);
        let to = (heading.unwrap_or(settings.space).checked_add_signed(step))
            .filter(|&to| to < settings.spaces.len());
        if let Some(to) = to {
            self.slide_to_space(to, cx);
        } else if heading.is_none() {
            self.nudge(step, cx);
        }
    }

    /// Shows the project a `step` to the left (-1) or to the right (1), as ⌥← and ⌥→ do: along
    /// the space's projects, and past its first or last into the space beside, at the project
    /// nearest, as a swipe brings that space in. A space with no project is passed
    /// over. On from the project a switch is already on its way to, so pressed again it goes one
    /// further. Past the first or last project of all there's none, and the space gives as it
    /// does at the first or last space; it doesn't wrap round.
    pub(super) fn step_project(&mut self, step: isize, cx: &mut Context<Self>) {
        let heading = self.heading(cx);
        let settings = settings::get(cx);
        let from = heading.unwrap_or(settings.space);
        let at = match heading {
            Some(goal) => (self.swipe.settling.as_ref())
                .and_then(|settling| settling.project.clone())
                .or_else(|| Some(settings.spaces.get(goal)?.shown_project()?.clone())),
            None => (self.shared.read(cx).workspace)
                .project(self.win)
                .map(|project| project.key.clone()),
        };
        let order: Vec<(usize, &Key, usize)> = (settings.spaces.iter().enumerate())
            .flat_map(|(space, held)| held.projects.iter().map(move |path| (space, path)))
            .filter_map(|(space, path)| {
                Some((
                    space,
                    path,
                    self.shared.read(cx).workspace.project_index(path)?,
                ))
            })
            .collect();
        let here = at.as_ref().and_then(|at| {
            (order.iter()).position(|&(space, path, _)| space == from && path == at)
        });
        let to = match here {
            Some(here) => here.checked_add_signed(step).and_then(|to| order.get(to)),
            None if step > 0 => order.iter().find(|&&(space, ..)| space >= from),
            None => order.iter().rev().find(|&&(space, ..)| space <= from),
        };
        let Some(&(space, path, index)) = to else {
            if heading.is_none() {
                self.nudge(step, cx);
            }
            return;
        };
        let path = path.clone();
        self.slide_to_space(space, cx);
        if settings::get(cx).space != space {
            if let Some(settling) = self.swipe.settling.as_mut() {
                settling.project = Some(path);
            }
            return;
        }
        self.shared
            .update(cx, |shared, cx| shared.select_project(index, cx));
    }

    /// Where the space a switch is on its way to is among them, until it's half-way and that
    /// space is shown.
    fn heading(&self, cx: &gpui_kit::App) -> Option<usize> {
        let goal = (self.swipe.settling.as_ref()).and_then(|settling| settling.goal)?;
        settings::get(cx).space_index(goal)
    }

    /// The space gives a little toward the side a `step` goes, where there's nothing to show,
    /// and settles back, as a swipe's rubber band does; with reduced motion, it stays still.
    pub(super) fn nudge(&mut self, step: isize, cx: &mut Context<Self>) {
        self.swipe.glide.throw(-(step as f32) * NUDGE);
        self.settle(None, cx);
    }

    /// Lets the spring take the space from where it is at the speed it has: to rest, or out the
    /// side away from the space at `goal`, which comes in from the other once it's half-way.
    /// With reduced motion it's at rest at once, the space at `goal` shown.
    fn settle(&mut self, goal: Option<usize>, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            self.swipe.glide.rest();
            self.swipe.settling = None;
            if let Some(goal) = goal {
                self.shared
                    .update(cx, |shared, cx| shared.show_space(goal, cx));
            }
            cx.notify();
            return;
        }
        let at = cx.background_executor().now();
        self.swipe.settling = Some(Settling {
            goal: goal.and_then(|goal| Some(settings::get(cx).spaces.get(goal)?.id)),
            project: None,
            at,
        });
        cx.notify();
    }

    /// Moves a settling space on by the time since it last moved, asking for the next frame until
    /// it rests. Called as the shell renders, so it moves once a frame, as the display refreshes.
    pub(crate) fn step_swipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settling) = self.swipe.settling.as_mut() else {
            return;
        };
        let now = cx.background_executor().now();
        let since = now.duration_since(settling.at);
        settling.at = now;
        let goal = settling.goal;
        let width = self.sidebar_width(cx);
        let settings = settings::get(cx);
        let shown = settings.space;
        let goal = goal
            .and_then(|goal| settings.space_index(goal))
            .filter(|&goal| goal != shown);
        let way = goal.map_or(0., |goal| if goal > shown { 1. } else { -1. });
        let swipe = &mut self.swipe;
        swipe.glide.spring(-way * width, since);
        if let Some(goal) = goal {
            if swipe.glide.offset * -way >= width / 2. {
                swipe.glide.offset += way * width;
                let project = swipe.settling.take().and_then(|settling| settling.project);
                swipe.settling = Some(Settling {
                    goal: None,
                    project: None,
                    at: now,
                });
                self.shared
                    .update(cx, |shared, cx| shared.show_space(goal, cx));
                let index =
                    project.and_then(|id| self.shared.read(cx).workspace.project_index(&id));
                if let Some(index) = index {
                    self.shared
                        .update(cx, |shared, cx| shared.select_project(index, cx));
                }
            }
        } else if swipe.glide.is_at_rest() {
            swipe.glide.rest();
            swipe.settling = None;
            return;
        }
        window.request_animation_frame();
    }
}
