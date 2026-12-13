//! What a held seat may keep (design 5.7): the terminals the app opened by tab for its held
//! callers, and the chats and worktrees they made. Room for each is held as it's asked for, so
//! calls made at once can't each find it. It counts until it's made, then while the window,
//! which follows its host, hasn't listed it yet, and once listed whenever the window lists it:
//! one gone counts no more, and one the window drops for a moment as its host's listings arrive
//! counts again as it's listed again. The marks follow every change of the window, so a listing
//! is never missed. Past a bound the next is refused. The marks live as long as the app does.

use std::collections::HashMap;

use std::path::PathBuf;

use gpui_kit::{App, Global};
use koyo_agent::protocol::ids::ThreadId;
use koyo_app_control::{ControlError, ErrorCode};
use koyo_term_control::HELD_TERMINALS;

use super::{main_shell, window_closed};
use crate::place::Seat;
use crate::shell::Shell;

/// The chats a seat's held callers may keep that they made.
pub(crate) const HELD_CHATS: usize = 8;
/// The worktrees a seat's held callers may keep that they made.
pub(crate) const HELD_WORKTREES: usize = 4;

/// What a seat makes that's bounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Made {
    /// A terminal opened by tab, by its pane.
    Terminal,
    /// A chat, by its id.
    Chat,
    /// A worktree, by its folder on the seat's host.
    Worktree,
}

impl Made {
    fn bound(self) -> usize {
        match self {
            Made::Terminal => HELD_TERMINALS,
            Made::Chat => HELD_CHATS,
            Made::Worktree => HELD_WORKTREES,
        }
    }

    /// What a seat at its bound is told.
    fn refused(self) -> ControlError {
        let bound = self.bound();
        ControlError::new(ErrorCode::ScopeDenied, match self {
            Made::Terminal => format!(
                "A chat on a server keeps at most {bound} terminals open in its worktree; close one first."
            ),
            Made::Chat => format!(
                "A chat on a server keeps at most {bound} chats it made in its worktree; the person can delete one."
            ),
            Made::Worktree => format!(
                "A chat on a server makes at most {bound} worktrees; the person can remove one."
            ),
        })
    }
}

/// One thing a seat made, or is making: what it's known by once it's made, and whether the
/// window ever listed it.
struct Mark {
    number: u64,
    known_by: Option<String>,
    listed: bool,
}

/// The marks of every seat, and the number of the next.
#[derive(Default)]
pub(super) struct Bounds {
    marks: HashMap<(Seat, Made), Vec<Mark>>,
    next: u64,
}

impl Global for Bounds {}

/// One more of what a seat makes, held against its bound from before it's made:
/// [`Reserved::made`] once it is, [`Reserved::failed`] if it wasn't.
#[must_use]
pub(super) struct Reserved {
    seat: Seat,
    made: Made,
    number: u64,
}

/// Whether the window lists `seat`'s `made` known by `known_by` now.
fn listed(shell: &Shell, (seat, made): (&Seat, Made), known_by: &str, cx: &App) -> bool {
    match made {
        Made::Terminal => (known_by.parse::<u64>())
            .is_ok_and(|id| shell.workspace.find_pane(|pane| pane.id == id).is_some()),
        Made::Chat => (shell.chats_on(&seat.host)).is_some_and(|chats| {
            chats.read(cx).summary(&ThreadId(known_by.to_owned())).is_some()
        }),
        Made::Worktree => {
            let made = Seat {
                host: seat.host,
                path: PathBuf::from(known_by),
            };
            shell.workspace.unit_at(&made).is_some()
        }
    }
}

/// What the window, `shell`, lists now of each mark: its seat and kind, its number, and whether
/// it's listed.
type Listing = Vec<((Seat, Made), u64, bool)>;

/// The window, `shell`, changed: each mark of what it lists now is noted as listed.
pub(crate) fn follow(shell: &Shell, cx: &mut App) {
    let now = listing(shell, cx);
    apply(now, cx);
}

fn listing(shell: &Shell, cx: &App) -> Listing {
    let Some(bounds) = cx.try_global::<Bounds>() else {
        return Vec::new();
    };
    (bounds.marks.iter())
        .flat_map(|(key, marks)| {
            marks.iter().map(move |mark| {
                let known_by = mark.known_by.as_deref();
                let listed = known_by.is_some_and(|known_by| listed(shell, (&key.0, key.1), known_by, cx));
                (key.clone(), mark.number, listed)
            })
        })
        .collect()
}

fn apply(now: Listing, cx: &mut App) {
    let bounds = cx.default_global::<Bounds>();
    for (key, number, listed) in now {
        let Some(marks) = bounds.marks.get_mut(&key) else {
            continue;
        };
        if let Some(mark) = marks.iter_mut().find(|mark| mark.number == number) {
            mark.listed |= listed;
        }
    }
}

/// Holds room for one more `made` of `seat`'s, counting what it holds as the window lists it
/// now. Past the bound, refused.
pub(super) fn reserve(seat: &Seat, made: Made, cx: &mut App) -> Result<Reserved, ControlError> {
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let now = listing(shell.read(cx), cx);
    let key = (seat.clone(), made);
    let gone: Vec<u64> = (now.iter())
        .filter(|(of, _, listed)| *of == key && !*listed)
        .map(|(_, number, _)| *number)
        .collect();
    apply(now, cx);
    let bounds = cx.default_global::<Bounds>();
    bounds.next += 1;
    let number = bounds.next;
    let marks = bounds.marks.entry(key).or_default();
    let held = (marks.iter())
        .filter(|mark| !(mark.listed && gone.contains(&mark.number)))
        .count();
    if held >= made.bound() {
        return Err(made.refused());
    }
    marks.push(Mark {
        number,
        known_by: None,
        listed: false,
    });
    Ok(Reserved {
        seat: seat.clone(),
        made,
        number,
    })
}

impl Reserved {
    /// It was made, and is known by `known_by`.
    pub fn made(self, known_by: String, cx: &mut App) {
        let marks = cx.default_global::<Bounds>().marks.get_mut(&(self.seat, self.made));
        if let Some(mark) = marks.and_then(|marks| marks.iter_mut().find(|mark| mark.number == self.number)) {
            mark.known_by = Some(known_by);
        }
    }

    /// It wasn't made: its room is free again.
    pub fn failed(self, cx: &mut App) {
        if let Some(marks) = cx.default_global::<Bounds>().marks.get_mut(&(self.seat, self.made)) {
            marks.retain(|mark| mark.number != self.number);
        }
    }
}
