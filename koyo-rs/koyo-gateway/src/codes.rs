//! The codes this gateway showed (`docs/remote.md` 4, Joining), kept in memory: each admits one
//! device once, until its lifetime ends, one that joins with it or a member that presents it,
//! and is known by an id of its own, which never says its secret.
//!
//! Wrong tries are counted by where they come from, a tailnet address being the tailnet's word
//! for a machine: a secret that matches no live code costs its source a try at every live code,
//! since a guess can aim at any. A source out of tries at a code is refused it from then on, the
//! right secret too, and the code stays for everyone else; a code that every source together got
//! wrong [`TRIES_IN_ALL`] times is gone. So one machine, which has at most two tailnet addresses,
//! spends at most six tries of a code and can't end it, and a code is guessed over its life with
//! odds of at most [`TRIES_IN_ALL`] in 10⁸, one in a million.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use koyo_gateway_control::{CodeId, Secret};

/// How many wrong secrets one source may present at a code.
pub const TRIES: u32 = 3;
/// How many wrong secrets, from every source together, end a code.
pub const TRIES_IN_ALL: u32 = 100;

#[derive(Default)]
pub struct Codes {
    live: Vec<Live>,
}

struct Live {
    id: CodeId,
    secret: Secret,
    until: Instant,
    /// The wrong secrets each source presented.
    wrong: HashMap<IpAddr, u32>,
    /// All of them.
    wrong_in_all: u32,
}

impl Live {
    fn takes_from(&self, source: IpAddr) -> bool {
        self.wrong.get(&source).copied().unwrap_or(0) < TRIES
    }
}

/// A code spent: its id, and when its lifetime ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spent {
    pub id: CodeId,
    pub until: Instant,
}

impl Codes {
    /// A new code, good from `now` for `lifetime`: its id and its secret.
    pub fn mint(&mut self, lifetime: Duration, now: Instant) -> io::Result<(CodeId, Secret)> {
        self.forget_expired(now);
        let until = now.checked_add(lifetime).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "a lifetime longer than time")
        })?;
        let id = CodeId::new()?;
        loop {
            let secret = Secret::new()?;
            if self.live.iter().all(|live| live.secret != secret) {
                self.live.push(Live {
                    id,
                    secret,
                    until,
                    wrong: HashMap::new(),
                    wrong_in_all: 0,
                });
                return Ok((id, secret));
            }
        }
    }

    /// The code whose secret `presented` is, from `source`, if it's live and still takes tries
    /// from there: spent now.
    pub fn spend(&mut self, presented: Secret, source: IpAddr, now: Instant) -> Option<Spent> {
        self.forget_expired(now);
        if let Some(at) = self
            .live
            .iter()
            .position(|live| live.secret == presented && live.takes_from(source))
        {
            let live = self.live.swap_remove(at);
            return Some(Spent {
                id: live.id,
                until: live.until,
            });
        }
        for live in self.live.iter_mut().filter(|live| live.takes_from(source)) {
            *live.wrong.entry(source).or_default() += 1;
            live.wrong_in_all += 1;
        }
        self.live.retain(|live| live.wrong_in_all < TRIES_IN_ALL);
        None
    }

    fn forget_expired(&mut self, now: Instant) {
        self.live.retain(|live| now < live.until);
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

    /// A secret none of `live` is.
    fn other_than(live: &[Secret]) -> Secret {
        ["0000 0000", "0000 0001", "0000 0002"]
            .into_iter()
            .map(|typed| typed.parse().unwrap())
            .find(|wrong| !live.contains(wrong))
            .unwrap()
    }

    #[test]
    fn a_source_out_of_tries_is_refused_and_the_code_stays_for_everyone_else() {
        let now = Instant::now();
        let mut codes = Codes::default();
        let (id, secret) = codes.mint(MINUTE, now).unwrap();
        let wrong = other_than(&[secret]);
        for _ in 0..TRIES {
            assert!(codes.spend(wrong, machine(1), now).is_none());
        }
        assert!(
            codes.spend(secret, machine(1), now).is_none(),
            "a source out of tries got in"
        );
        let ipv6: IpAddr = "fd7a:115c:a1e0::1".parse().unwrap();
        for _ in 0..TRIES {
            assert!(codes.spend(wrong, ipv6, now).is_none());
        }
        let spent = Spent {
            id,
            until: now + MINUTE,
        };
        assert_eq!(
            codes.spend(secret, machine(2), now),
            Some(spent),
            "one machine's tries ended the code"
        );
    }

    #[test]
    fn a_wrong_try_costs_its_source_a_try_at_every_live_code() {
        let now = Instant::now();
        let mut codes = Codes::default();
        let (first_id, first) = codes.mint(MINUTE, now).unwrap();
        let (second_id, second) = codes.mint(MINUTE, now).unwrap();
        let wrong = other_than(&[first, second]);
        for _ in 0..TRIES {
            assert!(codes.spend(wrong, machine(1), now).is_none());
        }
        assert!(codes.spend(first, machine(1), now).is_none());
        assert!(codes.spend(second, machine(1), now).is_none());
        let mut spent = |code, by| codes.spend(code, machine(by), now).map(|spent| spent.id);
        assert_eq!(spent(first, 2), Some(first_id));
        assert_eq!(spent(second, 3), Some(second_id));
    }

    #[test]
    fn wrong_tries_from_every_source_together_end_a_code() {
        let now = Instant::now();
        let mut codes = Codes::default();
        let (_, secret) = codes.mint(MINUTE, now).unwrap();
        let wrong = other_than(&[secret]);
        let sources = (1..=u8::MAX).map(machine);
        for source in sources.take((TRIES_IN_ALL / TRIES + 1) as usize) {
            for _ in 0..TRIES {
                assert!(codes.spend(wrong, source, now).is_none());
            }
        }
        assert!(
            codes.spend(secret, machine(u8::MAX), now).is_none(),
            "a code outlived its tries"
        );
    }
}
