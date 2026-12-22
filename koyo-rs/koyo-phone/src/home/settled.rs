//! What the home takes of each host, of the parts it's made of (`Part`): each part's answer is the
//! one its host gave last, kept until the host answers again, whatever happens to the host or its
//! services meanwhile. A host's answers are taken whole, on the connection up to it now: once every
//! part of it answered there, or said it can't be followed there, each asked on it, and of a Mac
//! its tabs and its spaces of one session with its app, they're taken together, so a host that
//! comes back, or a Mac's app that starts again, replaces all it said before at once. Until then
//! the home keeps what it took of the host last. A host the home took nothing of yet holds the home back while it's being
//! called or still answering; once it's out of reach, what it answered, if anything, is taken, and
//! the parts it never answered are none.

use crate::host::Reach;

/// A part of a host the home is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// Its projects and the worktrees of each.
    Projects,
    /// Its chats.
    Chats,
    /// Its terminals.
    Terminals,
    /// Of a Mac, the tabs of every worktree its app lists.
    Tabs,
    /// Of a Mac, the spaces of its sidebar.
    Spaces,
}

impl Part {
    /// The parts of a host the home is made of: a Mac's tabs and spaces too, when `mac`.
    pub fn of(mac: bool) -> &'static [Part] {
        if mac {
            &[Part::Projects, Part::Chats, Part::Terminals, Part::Tabs, Part::Spaces]
        } else {
            &[Part::Projects, Part::Chats, Part::Terminals]
        }
    }

    /// Whether a Mac's app says it.
    pub fn of_app(self) -> bool {
        matches!(self, Part::Tabs | Part::Spaces)
    }
}

/// Where a part was heard last: the connection it was asked on, by its number, and of a Mac's
/// tabs and spaces, the session with the Mac's app it was asked in, by its number; 0 for the
/// others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    pub on: u64,
    pub app: u64,
}

/// What the home does with what a host answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taking {
    /// Takes what it answered, all of it, in place of what it took of the host before.
    Take,
    /// Keeps what it took of the host before.
    Keep,
    /// Waits for it: it took nothing of the host yet, and the host hasn't said all it will.
    Wait,
}

/// What the home does with what a host that stands as `reach` says, a Mac when `mac`, answered,
/// `heard` saying where each part was heard last, `taken` whether the home took anything of the
/// host before.
pub fn taking(reach: Reach, mac: bool, heard: impl Fn(Part) -> Option<Heard>, taken: bool) -> Taking {
    let whole = match reach {
        Reach::Up(number) => {
            let on = (Part::of(mac).iter()).all(|part| heard(*part).is_some_and(|at| at.on == number));
            let app = |part| heard(part).map(|at| at.app);
            on && (!mac || app(Part::Tabs) == app(Part::Spaces))
        }
        Reach::Unreached => !taken,
        Reach::Calling => false,
    };
    match (whole, taken) {
        (true, _) => Taking::Take,
        (false, true) => Taking::Keep,
        (false, false) => Taking::Wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_on(number: u64) -> impl Fn(Part) -> Option<Heard> {
        move |_| Some(Heard { on: number, app: 1 })
    }

    fn on(number: u64) -> Heard {
        Heard { on: number, app: 1 }
    }

    #[test]
    fn a_host_up_is_taken_once_each_of_its_parts_answered_on_its_connection_now() {
        assert_eq!(taking(Reach::Up(2), true, all_on(2), false), Taking::Take);
        assert_eq!(taking(Reach::Up(2), true, all_on(2), true), Taking::Take);
        let no_spaces = |part| (part != Part::Spaces).then(|| on(2));
        assert_eq!(taking(Reach::Up(2), true, no_spaces, false), Taking::Wait, "a Mac's spaces");
        assert_eq!(taking(Reach::Up(2), false, no_spaces, false), Taking::Take, "a server's");
    }

    #[test]
    fn a_host_answering_again_on_a_new_connection_keeps_what_it_said_until_all_of_it_answered() {
        let tabs_before = |part| Some(if part == Part::Tabs { on(2) } else { on(3) });
        assert_eq!(taking(Reach::Up(3), true, tabs_before, true), Taking::Keep);
        assert_eq!(taking(Reach::Up(3), true, all_on(2), true), Taking::Keep);
        assert_eq!(taking(Reach::Up(3), true, all_on(3), true), Taking::Take);
    }

    #[test]
    fn a_macs_tabs_and_spaces_are_taken_together_of_one_session_with_its_app() {
        let started_again = |part| {
            let app = if part == Part::Tabs { 2 } else { 1 };
            Some(Heard { on: 3, app })
        };
        assert_eq!(taking(Reach::Up(3), true, started_again, true), Taking::Keep);
        assert_eq!(taking(Reach::Up(3), false, started_again, true), Taking::Take, "a server's");
        let both = |_| Some(Heard { on: 3, app: 2 });
        assert_eq!(taking(Reach::Up(3), true, both, true), Taking::Take);
    }

    #[test]
    fn a_host_lost_keeps_all_it_said_and_holds_nothing_back() {
        assert_eq!(taking(Reach::Calling, true, all_on(1), true), Taking::Keep);
        assert_eq!(taking(Reach::Unreached, true, all_on(1), true), Taking::Keep);
    }

    #[test]
    fn a_host_never_taken_holds_the_home_back_until_it_answered_or_is_out_of_reach() {
        assert_eq!(taking(Reach::Calling, false, all_on(1), false), Taking::Wait);
        assert_eq!(taking(Reach::Up(1), true, |_| None, false), Taking::Wait);
        assert_eq!(taking(Reach::Unreached, true, |_| None, false), Taking::Take);
    }
}