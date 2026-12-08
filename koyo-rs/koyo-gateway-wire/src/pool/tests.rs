use super::*;
use crate::device::{KeyPair, random};
use crate::framing::{self, MAX_FRAME};
use crate::wire::{ControlMessage, Verdict};

/// A device's key, as a test holds it.
impl KeyPair {
    fn new() -> KeyPair {
        KeyPair::from_seed(&random().unwrap()).unwrap()
    }

    /// Its word on itself: `name`, listening at `port` of a tailnet address, on Linux, `at`.
    fn says(&self, name: &str, port: u16, at: u64) -> Entry {
        Entry::signed(
            self,
            name.parse().unwrap(),
            Some(SocketAddr::from(([100, 64, 0, 1], port))),
            System::Linux,
            at,
        )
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
        "other".parse().unwrap(),
        Some(SocketAddr::from(([192, 0, 2, 1], 6278))),
        System::Linux,
        10,
    );
    let offer = Pool::of_one(other.device(), elsewhere.clone());
    assert!(!elsewhere.holds_for(&other.device(), &tailnet));
    assert!(pool.merge(&offer, &tailnet).unwrap().is_empty());
    assert!(pool.entry(&other.device()).is_none());
    let phone = Entry::signed(&other, "phone".parse().unwrap(), None, System::Ios, 11);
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

#[test]
fn the_largest_pool_fits_one_frame_twice_over() {
    let signer = KeyPair::new();
    let address = SocketAddr::from(([0xffff; 8], u16::MAX));
    let name: Name = "x".repeat(Name::MAX).parse().unwrap();
    let entry = Entry::signed(&signer, name, Some(address), System::MacOs, u64::MAX);
    let mut pool = Pool::default();
    for device in (0..MAX_KEYS).map(numbered) {
        pool.added.insert(device, entry.clone());
        pool.removed.insert(device);
    }
    assert_eq!(pool.keys(), MAX_KEYS);
    for frame in [
        framing::encode(&ControlMessage::Merge(pool.clone())),
        framing::encode(&ControlMessage::Answer {
            id: u32::MAX,
            answer: Ok(pool.clone()),
        }),
        framing::encode(&Verdict::Joined(pool)),
    ] {
        let len = frame.unwrap().len();
        assert!(
            len <= MAX_FRAME / 2,
            "the largest pool takes {len} bytes of a frame"
        );
    }
}

/// The word on itself of the device whose key the seed `[7; 32]` makes, as its gateway signed it
/// before devices said their system: "studio", at 100.64.0.1:6278, at 7.
const BEFORE_SYSTEMS: &str = r#"{"name":"studio","address":"100.64.0.1:6278","at":7,"signature":"d0a425740465f458e588e1388a1781aa76a43c6910b7136b0da36ad59ed9c7ff9b1802b1047442b73a578f9d8fd3f143177b8b8f1880adc05968ae0db6926904"}"#;

#[test]
fn an_entry_from_before_systems_holds_and_its_device_renews_it_with_its_system() {
    let seven = KeyPair::from_seed(&[7; 32]).unwrap();
    let before: Entry = serde_json::from_str(BEFORE_SYSTEMS).unwrap();
    assert_eq!(before.system(), None);
    assert!(before.holds_for(&seven.device(), &tailnet), "its signature holds as it was made");
    let mut pool = Pool::of_one(seven.device(), before.clone());

    let renewed = Entry::renewed(
        &seven,
        before.name(),
        before.address(),
        System::Linux,
        Some(&before),
    );
    assert_eq!(renewed.system(), Some(System::Linux));
    assert!(renewed.at() > before.at() && renewed.wins_over(&before));
    assert!(
        !pool.see(seven.device(), renewed.clone(), &tailnet).unwrap().is_empty(),
        "the system said is news"
    );
    assert_eq!(pool.member(&seven.device()).and_then(Entry::system), Some(System::Linux));
    let again = Entry::renewed(
        &seven,
        renewed.name(),
        renewed.address(),
        System::Linux,
        Some(&renewed),
    );
    assert_eq!(again, renewed, "said again, it says nothing new");

    let json = serde_json::to_string(&renewed).unwrap();
    let altered: Entry = serde_json::from_str(&json.replace("\"Linux\"", "\"macOS\"")).unwrap();
    assert_eq!(altered.system(), Some(System::MacOs));
    assert!(!altered.holds_for(&seven.device(), &tailnet), "only the device says its system");
    let unsaid: Entry = serde_json::from_str(&json.replace(",\"system\":\"Linux\"", "")).unwrap();
    assert!(!unsaid.holds_for(&seven.device(), &tailnet), "nor takes it back");
}
