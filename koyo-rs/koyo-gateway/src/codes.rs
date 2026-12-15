//! The code this gateway shows (DESIGN 3.5), kept in memory: one at a time, as SPAKE2 checks one
//! password a run, so a new code ends the one shown before. It admits one device once, until its
//! lifetime ends, one that joins with it or a member that joins again, and is known by an id of
//! its own, which never says its secret.
//!
//! A joiner's run tests one guess, online: the host's SPAKE2 message depends on the code, so each
//! run is a try of it, counted as it starts, by where it comes from, a tailnet address being the
//! tailnet's word for a machine. A run that ends with the joiner's right confirmation spends the
//! code; any other end, refused, stopped or out of time, leaves the try counted. A source out of
//! tries is refused the code from then on, and the code stays for everyone else; a code that every
//! source together tried [`TRIES_IN_ALL`] times is gone. So one machine, which has at most two
//! tailnet addresses, spends at most six tries of a code and can't end it, and a code is guessed
//! over its life with odds of at most [`TRIES_IN_ALL`] in 10⁸, one in a million.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use koyo_gateway_control::Secret;
use koyo_pool_api::local::CodeId;

/// How many tries one source may make at a code.
pub const TRIES: u32 = 3;
/// How many tries, from every source together, end a code.
pub const TRIES_IN_ALL: u32 = 100;

#[derive(Default)]
pub struct Codes {
    live: Option<Live>,
}

struct Live {
    id: CodeId,
    secret: Secret,
    until: Instant,
    /// The tries each source made that didn't spend it.
    tries: HashMap<IpAddr, u32>,
    /// All of them.
    tries_in_all: u32,
}

impl Codes {
    /// A new code, good from `now` for `lifetime`, in place of the one shown before: its id and
    /// its secret.
    pub fn mint(&mut self, lifetime: Duration, now: Instant) -> io::Result<(CodeId, Secret)> {
        let until = now.checked_add(lifetime).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "a lifetime longer than time")
        })?;
        let (id, secret) = (CodeId::new()?, Secret::new()?);
        self.live = Some(Live {
            id,
            secret,
            until,
            tries: HashMap::new(),
            tries_in_all: 0,
        });
        Ok((id, secret))
    }

    /// The code shown at `now`, if any.
    pub fn shows(&mut self, now: Instant) -> Option<CodeId> {
        self.forget_ended(now);
        self.live.as_ref().map(|live| live.id)
    }

    /// A try of the code shown at `now` from `source`, counted now: its id and secret; `None`
    /// when no code is shown or `source` is out of tries.
    pub fn start_try(&mut self, source: IpAddr, now: Instant) -> Option<(CodeId, Secret)> {
        self.forget_ended(now);
        let live = self.live.as_mut()?;
        let tries = live.tries.entry(source).or_default();
        if *tries >= TRIES {
            return None;
        }
        *tries += 1;
        live.tries_in_all += 1;
        Some((live.id, live.secret))
    }

    /// How a try of code `id` ended: `right`, it spends the code, if it's still the one shown;
    /// else the try stays counted. When the code spent ends its lifetime, if one was.
    pub fn tried(&mut self, id: CodeId, right: bool) -> Option<Instant> {
        let live = self.live.as_ref().filter(|live| live.id == id)?;
        if !right {
            return None;
        }
        let until = live.until;
        self.live = None;
        Some(until)
    }

    /// Lets go of the code shown once its lifetime ended or every source together tried it
    /// [`TRIES_IN_ALL`] times.
    fn forget_ended(&mut self, now: Instant) {
        if self
            .live
            .as_ref()
            .is_some_and(|live| now >= live.until || live.tries_in_all >= TRIES_IN_ALL)
        {
            self.live = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    /// The tailnet address of machine `n`.
    fn machine(n: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(100, 64, 0, n))
    }

    #[test]
    fn a_source_out_of_tries_is_refused_and_the_code_stays_for_everyone_else() {
        let now = Instant::now();
        let mut codes = Codes::default();
        let (id, _) = codes.mint(MINUTE, now).unwrap();
        for _ in 0..TRIES {
            let (tried, _) = codes.start_try(machine(1), now).unwrap();
            assert_eq!(codes.tried(tried, false), None);
        }
        assert!(
            codes.start_try(machine(1), now).is_none(),
            "a source out of tries got one"
        );
        let (tried, _) = codes.start_try(machine(2), now).unwrap();
        assert_eq!(codes.tried(tried, true), Some(now + MINUTE));
        assert_eq!(tried, id);
        assert!(
            codes.start_try(machine(3), now).is_none(),
            "a spent code took a try"
        );
    }

    #[test]
    fn a_new_code_ends_the_one_shown_before() {
        let now = Instant::now();
        let mut codes = Codes::default();
        let (first, _) = codes.mint(MINUTE, now).unwrap();
        let (tried, _) = codes.start_try(machine(1), now).unwrap();
        let (second, _) = codes.mint(MINUTE, now).unwrap();
        assert_eq!(codes.tried(tried, true), None, "the code before was spent");
        assert_eq!(codes.shows(now), Some(second));
        assert_ne!(first, second);
        assert_eq!(
            codes.shows(now + MINUTE),
            None,
            "a code outlived its lifetime"
        );
    }

    #[test]
    fn tries_from_every_source_together_end_a_code() {
        let now = Instant::now();
        let mut codes = Codes::default();
        codes.mint(MINUTE, now).unwrap();
        let sources = (1..=u8::MAX).map(machine);
        for source in sources.take((TRIES_IN_ALL / TRIES + 1) as usize) {
            for _ in 0..TRIES {
                if let Some((tried, _)) = codes.start_try(source, now) {
                    codes.tried(tried, false);
                }
            }
        }
        assert_eq!(codes.shows(now), None, "a code outlived its tries");
    }
}
