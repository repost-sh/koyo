use super::*;
use crate::device::{KeyPair, random};
use crate::framing::{self, MAX_FRAME};
use crate::wire::ControlMessage;

fn device() -> KeyPair {
    KeyPair::from_seed(&random().unwrap()).unwrap()
}

fn key(name: &str) -> Key {
    Key {
        kind: "file".parse().unwrap(),
        name: name.parse().unwrap(),
    }
}

fn bytes(text: &str) -> Value {
    Value::Bytes(Bytes::try_from(text.as_bytes().to_vec()).unwrap())
}

fn contents(text: &str) -> Value {
    Value::Contents {
        sha256: Sha256::of(text.as_bytes()),
        size: text.len() as u64,
        executable: false,
    }
}

fn anyone(_: &Record) -> bool {
    true
}

/// `records` merged one at a time, in the order given, into a set of none.
fn merged(records: &[&Record]) -> Records {
    let mut set = Records::default();
    for record in records {
        set.merge([(*record).clone()], &anyone);
    }
    set
}

#[test]
fn the_later_record_of_a_key_wins_whichever_order_they_meet_in() {
    let (one, two) = (device(), device());
    let old = Record::signed(&one, key("a"), bytes("old"), 10);
    let new = Record::signed(&two, key("a"), bytes("new"), 20);
    let other = Record::signed(&one, key("b"), bytes("b"), 5);
    let forward = merged(&[&old, &new, &other]);
    let backward = merged(&[&other, &new, &old]);
    assert_eq!(forward, backward);
    assert_eq!(forward.get(&key("a")), Some(&new));
    assert_eq!(forward.len(), 2);

    let mut set = merged(&[&new]);
    assert!(
        set.merge([old], &anyone).is_empty(),
        "an older record changed the set"
    );
    assert!(
        set.merge([new], &anyone).is_empty(),
        "a record held already changed the set"
    );
}

#[test]
fn of_two_records_of_one_time_the_greater_device_wins_then_the_greater_value() {
    let (one, two) = (device(), device());
    let (low, high) = if one.device() < two.device() {
        (&one, &two)
    } else {
        (&two, &one)
    };
    let lower = Record::signed(low, key("a"), bytes("z"), 10);
    let higher = Record::signed(high, key("a"), bytes("a"), 10);
    assert_eq!(merged(&[&lower, &higher]).get(&key("a")), Some(&higher));
    assert_eq!(merged(&[&higher, &lower]).get(&key("a")), Some(&higher));

    let first = Record::signed(&one, key("a"), bytes("a"), 10);
    let second = Record::signed(&one, key("a"), bytes("b"), 10);
    assert_eq!(merged(&[&first, &second]), merged(&[&second, &first]));
}

#[test]
fn a_removal_wins_as_a_value_does_and_an_older_value_doesnt_come_back() {
    let (one, two) = (device(), device());
    let value = Record::signed(&one, key("skill"), contents("v1"), 10);
    let removal = Record::signed(&two, key("skill"), Value::Removed, 20);
    let mut set = merged(&[&value, &removal]);
    assert_eq!(set.get(&key("skill")).map(Record::value), Some(&Value::Removed));
    assert!(
        set.merge([value], &anyone).is_empty(),
        "the value removed came back"
    );
    let again = Record::signed(&one, key("skill"), contents("v2"), 30);
    let change = set.merge([again.clone()], &anyone);
    assert_eq!(change.taken, vec![again]);
}

#[test]
fn a_record_is_taken_only_where_it_is_admitted() {
    let (member, stranger) = (device(), device());
    let ours = Record::signed(&member, key("a"), bytes("ours"), 10);
    let theirs = Record::signed(&stranger, key("b"), bytes("theirs"), 10);
    let mut set = Records::default();
    let change = set.merge([ours.clone(), theirs], &|record| {
        record.holds() && record.device() == member.device()
    });
    assert_eq!(change.taken, vec![ours]);
    assert!(set.get(&key("b")).is_none());
}

#[test]
fn a_record_holds_only_as_its_device_signed_it() {
    let (one, two) = (device(), device());
    let record = Record::signed(&one, key("a"), bytes("a"), 10);
    assert!(record.holds());
    let mut forged = record.clone();
    forged.value = bytes("b");
    assert!(!forged.holds(), "a changed value kept its signature");
    let mut claimed = record.clone();
    claimed.device = two.device();
    assert!(!claimed.holds(), "another device's key took the signature");
    let mut later = record;
    later.at = 11;
    assert!(!later.holds(), "a changed time kept its signature");
    let script = Record::signed(&one, key("s"), contents("echo"), 10);
    let mut runs = script.clone();
    runs.value = Value::Contents {
        sha256: Sha256::of(b"echo"),
        size: 4,
        executable: true,
    };
    assert!(script.holds());
    assert!(!runs.holds(), "contents made executable kept their signature");
}

#[test]
fn contents_no_record_names_any_more_are_said_once_and_only_then() {
    let one = device();
    let shared = Record::signed(&one, key("a"), contents("same"), 10);
    let twin = Record::signed(&one, key("b"), contents("same"), 10);
    let mut set = merged(&[&shared, &twin]);
    let replaced = set.merge(
        [Record::signed(&one, key("a"), contents("new"), 20)],
        &anyone,
    );
    assert!(replaced.unnamed.is_empty(), "contents b still names went");
    assert!(set.names(&Sha256::of(b"same")));
    let removed = set.merge([Record::signed(&one, key("b"), Value::Removed, 20)], &anyone);
    assert_eq!(removed.unnamed, vec![Sha256::of(b"same")]);
    assert!(!set.names(&Sha256::of(b"same")));

    let mut set = Records::default();
    let back_and_forth = set.merge(
        [
            Record::signed(&one, key("c"), contents("x"), 1),
            Record::signed(&one, key("c"), contents("y"), 2),
            Record::signed(&one, key("c"), contents("x"), 3),
        ],
        &anyone,
    );
    assert_eq!(
        back_and_forth.unnamed,
        vec![Sha256::of(b"y")],
        "contents named again in the same merge were said unnamed, or those passed over weren't"
    );
    assert_eq!(back_and_forth.taken.len(), 1, "one key, one record taken");
}

#[test]
fn dropping_a_devices_records_leaves_its_keys_unsaid_and_its_contents_unnamed() {
    let (kept, gone) = (device(), device());
    let ours = Record::signed(&kept, key("a"), contents("ours"), 10);
    let theirs = Record::signed(&gone, key("b"), contents("theirs"), 10);
    let shared = Record::signed(&gone, key("c"), contents("ours"), 10);
    let mut set = merged(&[&ours, &theirs, &shared]);
    let change = set.keep(&|device| *device == kept.device());
    assert_eq!(change.dropped, vec![key("b"), key("c")]);
    assert_eq!(change.unnamed, vec![Sha256::of(b"theirs")]);
    assert_eq!(set.iter().collect::<Vec<_>>(), vec![&ours]);
    assert!(
        set.merge([theirs], &|record| record.device() == kept.device())
            .is_empty()
    );
}

#[test]
fn a_set_is_its_records_in_a_file_and_on_the_wire() {
    let one = device();
    let set = merged(&[
        &Record::signed(&one, key("a"), bytes("a"), 1),
        &Record::signed(&one, key("b"), contents("b"), 2),
        &Record::signed(&one, key("c"), Value::Removed, 3),
    ]);
    let json = serde_json::to_string(&set).unwrap();
    assert!(json.contains(r#""bytes":"61""#), "bytes aren't hex in a file: {json}");
    let read: Records = serde_json::from_str(&json).unwrap();
    assert_eq!(read, set);
    assert!(read.names(&Sha256::of(b"b")));
    let mut cbor = Vec::new();
    ciborium::into_writer(&set, &mut cbor).unwrap();
    assert_eq!(ciborium::from_reader::<Records, _>(&cbor[..]).unwrap(), set);
    assert!(read.iter().all(Record::holds));
}

#[test]
fn a_key_and_a_value_are_bounded_where_they_are_made_and_where_they_are_decoded() {
    assert!("x".repeat(Kind::MAX).parse::<Kind>().is_ok());
    assert!("x".repeat(Kind::MAX + 1).parse::<Kind>().is_err());
    assert!("x".repeat(KeyName::MAX + 1).parse::<KeyName>().is_err());
    assert!("two\nlines".parse::<KeyName>().is_err());
    assert!(Bytes::try_from(vec![0; MAX_VALUE]).is_ok());
    assert!(Bytes::try_from(vec![0; MAX_VALUE + 1]).is_err());
    let mut over = Vec::new();
    ciborium::into_writer(&serde_bytes::ByteBuf::from(vec![0; MAX_VALUE + 1]), &mut over).unwrap();
    assert!(ciborium::from_reader::<Bytes, _>(&over[..]).is_err());
    let hex = format!("\"{}\"", hex::encode(vec![0; MAX_VALUE + 1]));
    assert!(serde_json::from_str::<Bytes>(&hex).is_err());
}

#[test]
fn the_largest_page_fits_one_frame() {
    let one = device();
    let largest: Vec<Record> = (0..PAGE)
        .map(|n| {
            let mut name = format!("{n:04}");
            name.push_str(&"x".repeat(KeyName::MAX - name.len()));
            Record::signed(
                &one,
                Key {
                    kind: "k".repeat(Kind::MAX).parse().unwrap(),
                    name: name.parse().unwrap(),
                },
                Value::Bytes(Bytes::try_from(vec![0xff; MAX_VALUE]).unwrap()),
                u64::MAX,
            )
        })
        .collect();
    let frame = framing::encode(&ControlMessage::Records(largest)).unwrap();
    assert!(
        frame.len() < MAX_FRAME,
        "a page of the largest records is {} bytes",
        frame.len()
    );
}
