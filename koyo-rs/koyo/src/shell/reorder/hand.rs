//! The tab in hand, and where among its list's tabs it would go: the pointer past the middle
//! of a tab moves it past that one, over the middle of one it joins that one, and pulled
//! off the list it's a chip for a pane's side.

use std::cell::{Cell, RefCell};

use gpui_kit::{Along as _, Axis, Bounds, Hsla, Pixels, Point, px};

use super::{List, beyond_ends, outside};

/// The middle share of a tab that joins what's held over it; the rest either side reorders.
const JOIN_ZONE: f32 = 0.6;
/// How far across its list a tab is pulled before it's off it. Back on it needs the pointer
/// over the list again, so a wobble at the edge doesn't flip between the two.
const PULL: f32 = 24.;

/// The tab in hand, shared by the rows, which take it up, the lists, which draw it under
/// the pointer, note where it would go and let it go there, and the chip under the
/// pointer, shown only once it's off its list.
#[derive(Default)]
pub struct TabHand {
    drag: RefCell<Option<Drag>>,
    /// The list whose tabs still slide into place after one was let go.
    settling: Cell<Option<List>>,
    /// Where, outside the lists, a tab let go is taken, as last drawn: the pinned pages' region,
    /// at the sidebar's head or on the top rail (`docs/sidebar.md` 11).
    /// Over it, a tab is off its list.
    elsewhere: Cell<Option<Bounds<Pixels>>>,
    /// Where the lists that take the tabs of the others are, as last drawn, each by the list it
    /// is: the loose pages, or the spot that stands for them while there's none
    /// (`docs/layout.md`). Over one, a tab of another list is off its own.
    takers: RefCell<Vec<(List, Bounds<Pixels>)>>,
    /// Where in the window a tab let go stays in it, as last drawn, while the window draws it: the
    /// sidebar and the top rail, by [`Keep`]. Let go anywhere else, inside the window or outside
    /// it, a tab no drop target takes is torn off into a window of its own (`shell/torn.rs`).
    keeps: Cell<[Option<Bounds<Pixels>>; 2]>,
    /// The row watched for, by its key, and where its list drew it once it has: what a window
    /// coming back shrinks into (`shell/torn/arrive.rs`).
    watching: Cell<Option<u64>>,
    watched: Cell<Option<Bounds<Pixels>>>,
}

struct Drag {
    list: List,
    key: u64,
    /// Which way its list runs, and where the list starts and ends along it, as last laid out.
    axis: Axis,
    span: Option<(Pixels, Pixels)>,
    /// Where the pointer took hold of it, from its corner.
    grab: Point<Pixels>,
    /// Where its list last drew its row, in the window, and where its chip was last drawn, from
    /// the pointer: what its card grows out of off its list, and shrinks back into
    /// (`shell/flight/card.rs`).
    row: Option<Bounds<Pixels>>,
    chip: Option<Bounds<Pixels>>,
    /// Its slot, as last drawn.
    from: usize,
    /// The slot it's over, where it goes when it's let go.
    to: usize,
    join: Option<Join>,
    /// Whether it's off its list, a chip over the panes.
    off: bool,
    /// Whether it has been off its list since it was taken up.
    left: bool,
    /// Whether letting go of it where the pointer is would tear it off, and whether its card
    /// shows so yet.
    tear: Tear,
}

impl Drag {
    /// Where along its list it's held with the pointer at `probe` along it, `len` long: as far in
    /// as the pointer took hold of it, between the list's ends as last laid out.
    fn held_along(&self, probe: Pixels, len: Pixels) -> Pixels {
        let held = probe - self.grab.along(self.axis);
        (self.span).map_or(held, |(start, end)| {
            held.clamp(start, (end - len).max(start))
        })
    }
}

/// Whether letting go of the tab in hand where the pointer is would tear it off
/// ([`TabHand::tearing`]), and whether it shows torn off ([`TabHand::torn`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tear {
    /// It wouldn't: it stays in the window.
    Kept,
    /// It would, its card not seen yet.
    Waiting,
    /// It would, its card seen over it.
    Torn,
}

/// A place in the window where a tab let go stays in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Sidebar,
    TopRail,
}

impl Keep {
    fn slot(self) -> usize {
        match self {
            Keep::Sidebar => 0,
            Keep::TopRail => 1,
        }
    }
}

/// The tab another one would join, and whether what joins it goes after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Join {
    pub onto: usize,
    pub after: bool,
}

/// What letting go of a tab over its list does, by slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    /// The tab at `from` goes to slot `to`, counted among the others.
    Move { from: usize, to: usize },
    /// The tab at `from` joins the tab at `onto`, on its right when `after`.
    Join {
        from: usize,
        onto: usize,
        after: bool,
    },
}

/// The tab in hand as a list draws it this frame.
#[derive(Clone, Copy)]
pub(super) struct Held {
    pub at: usize,
    /// Where it's drawn, from the list's start.
    pub pos: Pixels,
    pub len: Pixels,
    pub to: usize,
    pub join: Option<Join>,
    pub off: bool,
}

impl TabHand {
    /// Takes up the tab `key` of `list`, in slot `at`, held `grab` in from its corner, the list
    /// running along `axis`.
    pub fn take(&self, list: List, key: u64, at: usize, (grab, axis): (Point<Pixels>, Axis)) {
        self.elsewhere.set(None);
        self.takers.borrow_mut().clear();
        *self.drag.borrow_mut() = Some(Drag {
            list,
            key,
            axis,
            span: None,
            grab,
            row: None,
            chip: None,
            from: at,
            to: at,
            join: None,
            off: false,
            left: false,
            tear: Tear::Kept,
        });
    }

    /// The tab in hand, by its key, once it has been off its list: what takes a tab elsewhere
    /// in the sidebar shows for it from then until it's let go, so a tab moved along its own
    /// list moves nothing else, and nothing comes and goes as it crosses its list's edge.
    pub fn left_list(&self) -> Option<u64> {
        let drag = self.drag.borrow();
        drag.as_ref().filter(|drag| drag.left).map(|drag| drag.key)
    }

    /// Notes where, outside the lists, a tab let go is taken, as it's drawn there. It holds for
    /// the tab in hand: the next one taken up starts with none.
    pub fn taken_at(&self, place: Bounds<Pixels>) {
        self.elsewhere.set(Some(place));
    }

    /// Notes where a tab let go stays in the window, `keep`, as it's drawn there.
    pub fn keeps_at(&self, keep: Keep, place: Bounds<Pixels>) {
        let mut keeps = self.keeps.get();
        keeps[keep.slot()] = Some(place);
        self.keeps.set(keeps);
    }

    /// Which of the places a tab let go stays in the window draws this frame: the sidebar, if
    /// `sidebar`, and the top rail's tabs, if `top_rail`. One it doesn't draw keeps nothing.
    pub fn keeps_drawn(&self, sidebar: bool, top_rail: bool) {
        let [at_side, at_top] = self.keeps.get();
        self.keeps
            .set([at_side.filter(|_| sidebar), at_top.filter(|_| top_rail)]);
    }

    /// Whether a tab let go at `at` leaves where the window keeps it, as last drawn: what tears
    /// it off when no drop target takes it. Never before the window has drawn where it keeps one.
    pub fn leaves_at(&self, at: Point<Pixels>) -> bool {
        let keeps = self.keeps.get();
        let mut drawn = keeps.iter().flatten().peekable();
        drawn.peek().is_some() && !drawn.any(|place| place.contains(&at))
    }

    /// Notes where `list` takes a tab let go of another list, as it's drawn there, or the spot
    /// that stands for it while it's empty. It holds for the tab in hand, as `taken_at` does.
    pub fn takes_for(&self, list: List, place: Bounds<Pixels>) {
        let mut takers = self.takers.borrow_mut();
        takers.retain(|(taker, _)| *taker != list);
        takers.push((list, place));
    }

    /// Whether a tab of `list` at `at` is over where it's taken off its list: the pinned pages'
    /// region, or another list that takes it.
    fn taken(&self, list: List, at: Point<Pixels>) -> bool {
        let elsewhere = (self.elsewhere.get()).is_some_and(|place| place.contains(&at));
        let takers = self.takers.borrow();
        elsewhere || (takers.iter()).any(|(taker, place)| *taker != list && place.contains(&at))
    }

    /// The tab in hand, by its key.
    pub fn holding(&self) -> Option<u64> {
        self.drag.borrow().as_ref().map(|drag| drag.key)
    }

    /// Whether the tab in hand would join the one it's over.
    pub fn joining(&self) -> bool {
        self.drag
            .borrow()
            .as_ref()
            .is_some_and(|drag| drag.join.is_some())
    }

    /// Whether the chip under the pointer shows: no list's tab is in hand, or it's off its
    /// list.
    pub fn chip_shows(&self) -> bool {
        self.drag.borrow().as_ref().is_none_or(|drag| drag.off)
    }

    /// The tab in hand, by its key, while letting go of it where the pointer is would tear it off:
    /// it's off its list and outside where the window keeps it.
    pub fn tearing(&self) -> Option<u64> {
        let drag = self.drag.borrow();
        drag.as_ref()
            .filter(|drag| drag.tear != Tear::Kept)
            .map(|drag| drag.key)
    }

    /// The tab in hand, by its key, once it shows torn off: while it's [`TabHand::tearing`],
    /// from the moment its card is seen over it. Its row shows it gone already, as it would be
    /// (`shell/sidebar/rows.rs`), and its chip is gone, the card standing for both.
    pub fn torn(&self) -> Option<u64> {
        let drag = self.drag.borrow();
        drag.as_ref()
            .filter(|drag| drag.tear == Tear::Torn)
            .map(|drag| drag.key)
    }

    /// The card of the tab in hand is seen, or it has none to wait for: whether that's news.
    pub fn card_seen(&self) -> bool {
        let mut drag = self.drag.borrow_mut();
        let Some(drag) = drag.as_mut().filter(|drag| drag.tear == Tear::Waiting) else {
            return false;
        };
        drag.tear = Tear::Torn;
        true
    }

    /// Notes that the pointer is at `at`, for [`TabHand::tearing`], what's in hand torn off if
    /// let go outside where the window keeps it as `tears` says: whether that changed.
    pub fn note_pointer(&self, at: Point<Pixels>, tears: bool) -> bool {
        let leaves = self.leaves_at(at);
        let mut drag = self.drag.borrow_mut();
        let Some(drag) = drag.as_mut() else {
            return false;
        };
        let tear = match (tears && drag.off && leaves, drag.tear) {
            (false, _) => Tear::Kept,
            (true, Tear::Kept) => Tear::Waiting,
            (true, tear) => tear,
        };
        std::mem::replace(&mut drag.tear, tear) != tear
    }

    /// Watches for the row known by `key`, to find where its list draws it next ([`watched`]).
    ///
    /// [`watched`]: TabHand::watched
    pub fn watch_for(&self, key: u64) {
        self.watching.set(Some(key));
        self.watched.set(None);
    }

    /// Where the row watched for was drawn, once its list has drawn it: none if it hasn't. The
    /// watch ends.
    pub fn watched(&self) -> Option<Bounds<Pixels>> {
        self.watching.set(None);
        self.watched.take()
    }

    /// Notes where a list draws its rows, `keys` in `slots`: the one watched for, if it's among
    /// them.
    pub(super) fn note_rows(&self, keys: &[u64], slots: &[Bounds<Pixels>]) {
        let Some(key) = self.watching.get() else {
            return;
        };
        if let Some(at) = keys.iter().position(|listed| *listed == key) {
            self.watched.set(slots.get(at).copied());
        }
    }

    /// Where the pointer took hold of the tab in hand, from its corner.
    pub fn grabbed(&self) -> Point<Pixels> {
        (self.drag.borrow().as_ref()).map_or_else(Point::default, |drag| drag.grab)
    }

    /// Notes where the list draws the row of the tab in hand this frame, in the window.
    pub(super) fn row_drawn(&self, at: Bounds<Pixels>) {
        if let Some(drag) = self.drag.borrow_mut().as_mut() {
            drag.row = Some(at);
        }
    }

    /// Notes where the chip under the pointer is drawn this frame, from the pointer.
    pub fn chip_drawn(&self, from_pointer: Bounds<Pixels>) {
        if let Some(drag) = self.drag.borrow_mut().as_mut() {
            drag.chip = Some(from_pointer);
        }
    }

    /// Where the tab in hand shows with the pointer at `pointer`, in the window, as it was last
    /// drawn: on its list, its row where the pointer holds it along the list; off it, its chip
    /// under the pointer, or, with none, its row back in its place. None before its list drew it.
    pub fn shows_at(&self, pointer: Point<Pixels>) -> Option<Bounds<Pixels>> {
        let drag = self.drag.borrow();
        let drag = drag.as_ref()?;
        let row = drag.row?;
        if drag.off {
            return Some(drag.chip.map_or(row, |chip| chip + pointer));
        }
        let along = drag.held_along(pointer.along(drag.axis), row.size.along(drag.axis));
        Some(Bounds::new(
            row.origin.apply_along(drag.axis, |_| along),
            row.size,
        ))
    }

    /// Whether `list`'s tabs are still sliding into place after one was let go.
    pub(super) fn settling(&self, list: List) -> bool {
        self.settling.get() == Some(list)
    }

    /// `list`'s tabs are all in place.
    pub(super) fn settled(&self, list: List) {
        if self.settling(list) {
            self.settling.set(None);
        }
    }

    /// Lets go of the tab in hand where it was taken up, as Escape does: it goes nowhere, and its
    /// list settles.
    pub fn let_go(&self) {
        if let Some(drag) = self.drag.borrow_mut().take() {
            self.settling.set(Some(drag.list));
        }
    }

    /// Lets go of the tab in hand: what it does, when it's `list`'s and on it.
    pub(super) fn release(&self, list: List) -> Option<Drop> {
        let drag = self.drag.borrow_mut().take()?;
        self.settling.set(Some(drag.list));
        if drag.list != list || drag.off {
            return None;
        }
        Some(match drag.join {
            Some(Join { onto, after }) => Drop::Join {
                from: drag.from,
                onto,
                after,
            },
            None => Drop::Move {
                from: drag.from,
                to: drag.to,
            },
        })
    }

    /// The tab in hand among `slots` of `list`, where the pointer at `at` has it, noting
    /// where it would go. Once gpui's drag is over, or its tab is gone, there is none, and
    /// its list settles.
    pub(super) fn place(
        &self,
        list: &Laid,
        slots: &[Bounds<Pixels>],
        at: Point<Pixels>,
        held: bool,
    ) -> Option<Held> {
        let mut hand = self.drag.borrow_mut();
        let drag = hand.as_mut()?;
        if drag.list != list.id && held {
            return None;
        }
        let index = list.keys.iter().position(|key| *key == drag.key);
        let (Some(index), true) = (index, held) else {
            self.settling.set(Some(drag.list));
            *hand = None;
            return None;
        };
        let (axis, bounds) = (list.axis, list.bounds);
        let outside = outside(axis, bounds, at);
        let tabs = matches!(list.holds, Holds::Tabs { .. });
        let leaves = !matches!(list.holds, Holds::Rows { leaves: false });
        let taken = self.taken(drag.list, at);
        let pulled = taken
            || beyond_ends(axis, bounds, at)
            || if drag.off {
                outside > px(0.)
            } else {
                outside > px(PULL)
            };
        drag.off = if leaves { pulled } else { self.leaves_at(at) };
        drag.left |= drag.off;
        drag.from = index;
        let start = bounds.origin.along(axis);
        drag.span = Some((start, start + bounds.size.along(axis)));
        let len = slots[index].size.along(axis);
        let pos = if drag.off {
            (drag.to, drag.join) = (index, None);
            slots[index].origin.along(axis) - start
        } else {
            let probe = at.along(axis);
            let others = (slots.iter().enumerate()).filter(|(other, _)| *other != index);
            let over_middle = others.clone().find_map(|(onto, slot)| {
                let (from, extent) = (slot.origin.along(axis), slot.size.along(axis));
                let inset = extent * ((1. - JOIN_ZONE) / 2.);
                let over = probe >= from + inset && probe <= from + extent - inset;
                over.then(|| Join {
                    onto,
                    after: at.x > slot.center().x,
                })
            });
            drag.join = over_middle.filter(|_| tabs);
            drag.to = match drag.join {
                Some(Join { onto, .. }) if onto > index => onto - 1,
                Some(Join { onto, .. }) => onto + 1,
                None => (others)
                    .filter(|(_, slot)| slot.center().along(axis) < probe)
                    .count(),
            };
            drag.held_along(probe, len) - start
        };
        Some(Held {
            at: index,
            pos,
            len,
            to: drag.to,
            join: drag.join,
            off: drag.off,
        })
    }
}

/// What a list holds, which says what one held over it can do besides move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Holds {
    /// A checkout's tabs: one held over another's middle joins it, lit in `accent`, and one
    /// taken off the list is a chip for a pane's side or, down the sidebar, another checkout's
    /// list.
    Tabs { accent: Hsla },
    /// Rows that only move: a project's worktrees in the sidebar (`docs/sidebar.md` 5) and the
    /// space's projects, which stay on their list; and, as `leaves` says, the spaces' marks along
    /// the sidebar's foot (`docs/layout.md`), one pulled well off the row sliding back into its
    /// slot, to change nothing let go there.
    Rows { leaves: bool },
    /// A space's loose pages, down the sidebar or along the top rail (`docs/sidebar.md` 11): they
    /// move, and one taken off the list is a chip for a checkout's list or the pinned pages, but
    /// none joins another, as each is a page. They take the tabs of the other lists: one held over
    /// them is off its own.
    Pages,
}

/// A list as it's laid out this frame, its own facts beside its tabs: which list it is, what it
/// holds, which way it runs, its tabs' keys, and where it is.
pub(super) struct Laid {
    pub id: List,
    pub holds: Holds,
    pub axis: Axis,
    pub keys: Vec<u64>,
    pub bounds: Bounds<Pixels>,
}

#[cfg(test)]
mod tests;
