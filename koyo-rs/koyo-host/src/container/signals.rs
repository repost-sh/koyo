//! The signals `koyo container exec` is sent, passed on to its program in the container. They're
//! held from the start of the process, before any thread, so every thread holds them and none
//! is taken by one before a thread of its own waits for them (`sigwait`). A signal goes on by
//! its name, which the container's `kill` sends with that system's number (design R1): to a
//! terminal's foreground job, or to a piped program's process group ([`Running::signal`]). A
//! change of this terminal's size goes on as the program's terminal's ([`Running::resize`]).
//! A signal that can't be passed on, as the program has just ended, is let go. `KILL` can't be
//! held: the command ends, its exec's control connection closes, and Incus kills the program it
//! started (F06).
//!
//! A held signal whose default is to be ignored may be dropped as it comes rather than wait
//! (POSIX leaves it open, and macOS drops it), so `WINCH` is given a handler that does nothing
//! while it's held: it waits for `sigwait`, and the handler never runs.

use std::io;
use std::marker::PhantomData;
use std::sync::Arc;

use koyo_place::{Running, Window};

use super::relay;
use crate::blocking;

/// The signals passed on by name.
const FORWARDED: [(libc::c_int, &str); 8] = [
    (libc::SIGINT, "INT"),
    (libc::SIGTERM, "TERM"),
    (libc::SIGHUP, "HUP"),
    (libc::SIGQUIT, "QUIT"),
    (libc::SIGUSR1, "USR1"),
    (libc::SIGUSR2, "USR2"),
    (libc::SIGTSTP, "TSTP"),
    (libc::SIGCONT, "CONT"),
];

/// The signals passed on held on the thread that holds this, with what it held before: made
/// before the process starts a thread, so each it starts holds them too. Never sent to another
/// thread, whose own it doesn't hold.
pub struct Held {
    set: libc::sigset_t,
    before: libc::sigset_t,
    /// `WINCH`'s handler before.
    resized_before: libc::sighandler_t,
    this_thread: PhantomData<*const ()>,
}

/// What the signals reach: the program, piped or in a terminal.
pub(super) enum Reached {
    Piped(Arc<Running>),
    Terminal(Arc<Running<Window>>),
}

/// Holds the signals passed on, and a change of the terminal's size, on this thread: call it
/// before the process starts any thread.
pub fn hold() -> Held {
    let handler: extern "C" fn(libc::c_int) = while_held;
    let handler = handler as libc::sighandler_t;
    // SAFETY: the sets are this function's own, made empty before they're read; the calls
    // change this thread's held signals and `WINCH`'s handler alone, one that does nothing.
    unsafe {
        let mut set = std::mem::zeroed::<libc::sigset_t>();
        let mut before = std::mem::zeroed::<libc::sigset_t>();
        libc::sigemptyset(&raw mut set);
        for (number, _) in FORWARDED {
            libc::sigaddset(&raw mut set, number);
        }
        libc::sigaddset(&raw mut set, libc::SIGWINCH);
        libc::pthread_sigmask(libc::SIG_BLOCK, &raw const set, &raw mut before);
        let resized_before = libc::signal(libc::SIGWINCH, handler);
        Held {
            set,
            before,
            resized_before,
            this_thread: PhantomData,
        }
    }
}

/// `WINCH`'s handler while it's held, which never runs.
extern "C" fn while_held(_: libc::c_int) {}

impl Held {
    /// Holds on this thread what it held before, and gives `WINCH` its handler before, for a
    /// program this process becomes, which gets those signals itself; one that came meanwhile
    /// reaches the process as it lets go.
    pub fn release(self) {
        // SAFETY: the set and the handler are the ones `hold` read, and the calls change this
        // thread's held signals and `WINCH`'s handler alone.
        unsafe {
            libc::pthread_sigmask(libc::SIG_SETMASK, &raw const self.before, std::ptr::null_mut());
            libc::signal(libc::SIGWINCH, self.resized_before);
        }
    }
}

/// Passes the signals `held` holds on to `reached`, from a thread of its own for as long as
/// the process runs.
pub(super) fn forward(held: &Held, reached: Reached) -> io::Result<()> {
    let set = held.set;
    blocking::thread("container-signals", move |_| {
        loop {
            let mut number = 0;
            // SAFETY: `set` is this closure's own, as `hold` made it, and `number` the place
            // `sigwait` writes the signal it took.
            if unsafe { libc::sigwait(&raw const set, &raw mut number) } != 0 {
                return;
            }
            reached.reach(number);
        }
    })
}

impl Reached {
    fn reach(&self, number: libc::c_int) {
        if number == libc::SIGWINCH {
            if let Reached::Terminal(running) = self
                && let Ok(size) = relay::size()
            {
                drop(running.resize(size));
            }
            return;
        }
        let Some((_, name)) = FORWARDED.iter().find(|(signal, _)| *signal == number) else {
            return;
        };
        drop(match self {
            Reached::Piped(running) => running.signal(name),
            Reached::Terminal(running) => running.signal(name),
        });
    }
}
