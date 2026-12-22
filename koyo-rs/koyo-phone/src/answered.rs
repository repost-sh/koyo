//! What each host answered last of something the phone follows of it, and a number that moves each
//! time that changes, its revision, so what's made of it (`home`) takes it again only once it did:
//! what a host's list keeps as its host says it (`set`, `change`), and what the home took of it
//! (`take`, `put`), each with the revision it was taken at. Revisions never repeat.

use std::collections::HashMap;

use koyo_pool_api::DeviceId;

/// What each host answered last, with its revision.
pub struct Answered<T> {
    hosts: HashMap<DeviceId, (T, u64)>,
    /// The revision the next change takes.
    next: u64,
}

impl<T> Default for Answered<T> {
    fn default() -> Answered<T> {
        Answered {
            hosts: HashMap::new(),
            next: 1,
        }
    }
}

impl<T> Answered<T> {
    /// What `host` answered last; none before it answered.
    pub fn get(&self, host: &DeviceId) -> Option<&T> {
        self.hosts.get(host).map(|(value, _)| value)
    }

    /// The revision of what `host` answered last; none before it answered.
    pub fn revision(&self, host: &DeviceId) -> Option<u64> {
        self.hosts.get(host).map(|(_, revision)| *revision)
    }

    pub fn contains(&self, host: &DeviceId) -> bool {
        self.hosts.contains_key(host)
    }

    /// Each host's answer.
    pub fn iter(&self) -> impl Iterator<Item = (&DeviceId, &T)> {
        self.hosts.iter().map(|(host, (value, _))| (host, value))
    }

    /// Forgets what `host` answered: it was removed.
    pub fn remove(&mut self, host: &DeviceId) {
        self.hosts.remove(host);
    }

    /// Changes what `host` answered as `change` does, which says whether it changed it, under a new
    /// revision when it did; nothing before it answered. Whether it changed.
    pub fn change(&mut self, host: &DeviceId, change: impl FnOnce(&mut T) -> bool) -> bool {
        let Some((value, revision)) = self.hosts.get_mut(host) else {
            return false;
        };
        if !change(value) {
            return false;
        }
        *revision = self.next;
        self.next += 1;
        true
    }

    /// Keeps `value` as what `host` answered at `revision`, as it was taken from where it was kept.
    pub fn put(&mut self, host: DeviceId, value: T, revision: u64) {
        self.hosts.insert(host, (value, revision));
    }
}

impl<T: Default> Answered<T> {
    /// Changes what was taken of `host` as `change` does, to what it answered at `revision`.
    pub fn update(&mut self, host: DeviceId, revision: u64, change: impl FnOnce(&mut T)) {
        let (value, at) = self.hosts.entry(host).or_default();
        change(value);
        *at = revision;
    }
}

impl<T: PartialEq> Answered<T> {
    /// `host` answered `value`: kept under a new revision, unless it's what it answered last.
    /// Whether it changed.
    pub fn set(&mut self, host: DeviceId, value: T) -> bool {
        if self.get(&host) == Some(&value) {
            return false;
        }
        self.hosts.insert(host, (value, self.next));
        self.next += 1;
        true
    }
}

impl<T: Clone> Answered<T> {
    /// Takes what `answered` holds of `host` in, where its revision moved since it was taken last:
    /// whether it did.
    pub fn take(&mut self, answered: &Answered<T>, host: DeviceId) -> bool {
        let Some((value, revision)) = answered.hosts.get(&host) else {
            return false;
        };
        if self.revision(&host) == Some(*revision) {
            return false;
        }
        self.hosts.insert(host, (value.clone(), *revision));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::hosts;

    #[test]
    fn an_answer_is_taken_again_only_once_it_changed() {
        let (mac, _) = hosts();
        let mut kept = Answered::default();
        let mut taken = Answered::default();
        assert!(kept.set(mac, vec![1]));
        assert!(taken.take(&kept, mac));
        assert!(!kept.set(mac, vec![1]), "the same answer");
        assert!(!taken.take(&kept, mac), "nothing moved");
        assert!(kept.change(&mac, |value| {
            value.push(2);
            true
        }));
        assert!(taken.take(&kept, mac));
        assert_eq!(taken.get(&mac), Some(&vec![1, 2]));
    }
}
