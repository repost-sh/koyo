use super::*;
use crate::device::{KeyPair, random};

/// The build the tests' devices run.
pub(crate) fn build(commit: char) -> Build {
    Build {
        release: "1.9.0".parse().unwrap(),
        commit: commit.to_string().repeat(40).parse().unwrap(),
    }
}

/// What a device says of itself: `name`, at `address`, running `system` and [`build`] `a`.
pub(crate) fn describing(name: &str, address: Option<SocketAddr>, system: System) -> Description {
    Description {
        name: name.parse().unwrap(),
        address,
        system,
        build: build('a'),
    }
}

/// A device's key, as a test holds it.
impl KeyPair {
    fn new() -> KeyPair {
        KeyPair::from_seed(&random().unwrap()).unwrap()
    }

    /// Its word on itself: `name`, listening at `port` of a tailnet address, on Linux, `at`.
    fn says(&self, name: &str, port: u16, at: u64) -> Entry {
        let address = Some(SocketAddr::from(([100, 64, 0, 1], port)));
        Entry::signed(self, describing(name, address, System::Linux), at)
    }

    fn alone(&self, name: &str, port: u16, at: u64) -> Pool {
        Pool::of_one(self.device(), self.says(name, port, at))
    }
}

/// The `n`th of many made-up keys.
fn numbered(n: usize) -> DeviceId {
    let mut key = [0xee; 32];
    key[..8].copy_from_slice(&n.to_le_bytes());
    DeviceId::from_bytes(key)
}

fn anywhere(_: IpAddr) -> bool {
    true
}

fn tailnet(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(ip) if ip.octets()[0] == 100)
}

#[test]
fn merging_is_the_union_and_says_what_was_new() {
    let (one, two, three) = (KeyPair::new(), KeyPair::new(), KeyPair::new());
    let mut a = one.alone("a", 1, 10);
    let mut b = two.alone("b", 2, 10);
    assert!(
        !b.see(three.device(), three.says("c", 3, 10), &anywhere)
            .unwrap()
            .is_empty()
    );
    let change = a.merge(&b, &anywhere).unwrap();
    assert_eq!(change, b);
    assert_eq!(a.members().count(), 3);
    assert!(
        a.merge(&b, &anywhere).unwrap().is_empty(),
        "a second merge brings nothing"
    );
    let mut back = b.clone();
    assert!(!back.merge(&a, &anywhere).unwrap().is_empty());
    assert_eq!(back, a, "merged either way round, the copies agree");
}

#[test]
fn the_latest_sighting_wins_whichever_copy_has_it() {
    let one = KeyPair::new();
    let mut old = one.alone("a", 1, 10);
    let new = one.alone("a", 9, 20);
    let mut copy = new.clone();
    assert_eq!(old.merge(&new, &anywhere).unwrap(), new);
    assert!(
        copy.merge(&one.alone("a", 1, 10), &anywhere)
            .unwrap()
            .is_empty()
    );
    assert_eq!(old, copy);
    assert_eq!(
        old.member(&one.device()).and_then(Entry::address),
        new.entry(&one.device()).and_then(Entry::address)
    );
}

#[test]
fn a_removed_key_is_never_a_member_again() {
    let (one, two) = (KeyPair::new(), KeyPair::new());
    let mut pool = one.alone("a", 1, 10);
    assert!(
        !pool
            .see(two.device(), two.says("b", 2, 10), &anywhere)
            .unwrap()
            .is_empty()
    );
    let change = pool.remove(two.device()).unwrap();
    assert_eq!(change.removed, BTreeSet::from([two.device()]));
    assert!(!pool.is_member(&two.device()) && pool.is_removed(&two.device()));
    assert!(
        !pool
            .merge(&two.alone("b", 2, 99), &anywhere)
            .unwrap()
            .is_empty()
    );
    assert!(
        !pool.is_member(&two.device()),
        "a later sighting doesn't bring it back"
    );
    assert_eq!(pool.members().count(), 1);
}

#[test]
fn only_a_device_says_where_it_is_and_anyone_passes_it_on() {
    let (host, forger, stranger) = (KeyPair::new(), KeyPair::new(), KeyPair::new());
    let mut pool = host.alone("host", 1, 10);
    let mut offer = Pool::of_one(host.device(), forger.says("host", 9, u64::MAX));
    offer
        .see(forger.device(), forger.says("forger", 2, 10), &anywhere)
        .unwrap();
    offer
        .added
        .insert(stranger.device(), forger.says("stranger", 3, 10));
    let change = pool.merge(&offer, &anywhere).unwrap();
    assert_eq!(
        change
            .entries()
            .map(|(device, _)| *device)
            .collect::<Vec<_>>(),
        vec![forger.device()],
        "an entry signed by another key than the one it sits under was taken"
    );
    assert_eq!(pool.entry(&host.device()), Some(&host.says("host", 1, 10)));
    assert!(pool.entry(&stranger.device()).is_none());

    let mut relayed = Pool::default();
    assert!(
        !relayed
            .merge(&host.alone("host", 5, 20), &anywhere)
            .unwrap()
            .is_empty()
    );
    let mut far = forger.alone("forger", 2, 10);
    assert!(!far.merge(&relayed, &anywhere).unwrap().is_empty());
    assert!(!pool.merge(&far, &anywhere).unwrap().is_empty());
    assert_eq!(
        pool.member(&host.device()).and_then(Entry::address),
        Some(SocketAddr::from(([100, 64, 0, 1], 5))),
        "an entry its device signed, passed on twice, wasn't taken"
    );
}

#[test]
fn an_entry_whose_address_the_network_doesnt_admit_is_not_taken() {
    let (host, other) = (KeyPair::new(), KeyPair::new());
    let mut pool = host.alone("host", 1, 10);
    let elsewhere = Entry::signed(
        &other,
        describing(
            "other",
            Some(SocketAddr::from(([192, 0, 2, 1], 6278))),
            System::Linux,
        ),
        10,
    );
    let offer = Pool::of_one(other.device(), elsewhere.clone());
    assert!(!elsewhere.holds_for(&other.device(), &tailnet));
    assert!(pool.merge(&offer, &tailnet).unwrap().is_empty());
    assert!(pool.entry(&other.device()).is_none());
    let phone = Entry::signed(&other, describing("phone", None, System::Ios), 11);
    assert!(
        !pool
            .see(other.device(), phone, &tailnet)
            .unwrap()
            .is_empty()
    );
    assert!(
        pool.member(&other.device()).is_some(),
        "an entry with no address was refused"
    );
}

#[test]
fn a_merge_past_the_most_keys_is_refused_whole() {
    let (host, last, over) = (KeyPair::new(), KeyPair::new(), KeyPair::new());
    let mut pool = host.alone("host", 1, 10);
    pool.removed = (0..MAX_KEYS - 2).map(numbered).collect();
    assert_eq!(pool.keys(), MAX_KEYS - 1);
    let mut offer = last.alone("last", 2, 10);
    offer.added.insert(over.device(), over.says("over", 3, 10));
    let before = pool.clone();
    assert_eq!(pool.merge(&offer, &anywhere), Err(Full));
    assert_eq!(pool, before, "a refused merge took something");
    assert_eq!(
        pool.merge(&last.alone("last", 2, 10), &anywhere)
            .map(|change| change.keys()),
        Ok(1)
    );
    assert_eq!(pool.keys(), MAX_KEYS);
    assert!(
        pool.remove(last.device()).is_ok(),
        "a full pool refused to remove a member"
    );
    assert!(!pool.is_member(&last.device()));
    assert_eq!(pool.remove(over.device()), Err(Full));
    assert!(pool.merge(&host.alone("host", 4, 11), &anywhere).is_ok());
}

/// The word on itself of the device whose key the seed `[7; 32]` makes, as its gateway signed it
/// before entries said their build: "studio", at 100.64.0.1:6278, on Linux, at 7.
const BEFORE_BUILDS: &str = r#"{"name":"studio","address":"100.64.0.1:6278","system":"Linux","at":7,"signature":"d0a425740465f458e588e1388a1781aa76a43c6910b7136b0da36ad59ed9c7ff9b1802b1047442b73a578f9d8fd3f143177b8b8f1880adc05968ae0db6926904"}"#;

#[test]
fn an_entry_holds_for_the_build_it_was_signed_with_and_no_other() {
    let seven = KeyPair::from_seed(&[7; 32]).unwrap();
    let address = Some(SocketAddr::from(([100, 64, 0, 1], 6278)));
    let signed = Entry::signed(&seven, describing("studio", address, System::Linux), 7);
    assert_eq!(signed.build(), &build('a'));
    assert!(signed.holds_for(&seven.device(), &tailnet));

    let json = serde_json::to_string(&signed).unwrap();
    let other = build('b');
    let rebuilt = json.replace(build('a').commit.as_str(), other.commit.as_str());
    let altered: Entry = serde_json::from_str(&rebuilt).unwrap();
    assert_eq!(altered.build(), &other);
    assert!(
        !altered.holds_for(&seven.device(), &tailnet),
        "only the device says its build"
    );
    let released: Entry = serde_json::from_str(&json.replace("1.9.0", "1.9.1")).unwrap();
    assert!(
        !released.holds_for(&seven.device(), &tailnet),
        "nor its release"
    );
    assert!(
        serde_json::from_str::<Entry>(BEFORE_BUILDS).is_err(),
        "an entry signed before entries said their build doesn't read"
    );

    let mut pool = Pool::of_one(seven.device(), signed.clone());
    let updated = Entry::renewed(
        &seven,
        Description {
            build: other.clone(),
            ..signed.description()
        },
        Some(&signed),
    );
    assert_eq!(updated.build(), &other);
    assert!(updated.at() > signed.at() && updated.wins_over(&signed));
    assert!(
        !pool
            .see(seven.device(), updated.clone(), &tailnet)
            .unwrap()
            .is_empty(),
        "the build said is news"
    );
    assert_eq!(pool.member(&seven.device()).map(Entry::build), Some(&other));
    let again = Entry::renewed(&seven, updated.description(), Some(&updated));
    assert_eq!(again, updated, "said again, it says nothing new");
}
