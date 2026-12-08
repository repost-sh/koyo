//! The pool's records across gateways (`docs/hosts.md` 5.2): a record written on one reaches the
//! others and those following them; the later of two wins whichever order they meet in; a
//! removal holds against an older value a gateway comes back with; contents too big for a frame
//! reach a gateway that lacks them, checked against their hash; a record the pool doesn't admit
//! is refused; records and contents outlive a restart; contents no record names are deleted; a
//! device removed takes its records with it; and a control connection whose caller keeps no
//! records, as a phone's, carries none either way.

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use koyo_gateway_control::{
    Ask, Bytes, ControlMessage, Followed, Greeting, Key, Kind, Record, Sha256, Signer as _,
    Value, WIRE, Writing, framing,
};

use super::by_hand::{Answer, Device, FakeHost};
use super::{Beating, Host, WAIT, release, wait_until};

fn kind() -> Kind {
    "file".parse().unwrap()
}

fn key(name: &str) -> Key {
    Key {
        kind: kind(),
        name: name.parse().unwrap(),
    }
}

/// Contents to write, which don't run as a program.
fn file_of(contents: &[u8]) -> Writing<'_> {
    Writing::Contents {
        contents,
        executable: false,
    }
}

fn bytes(text: &str) -> Bytes {
    Bytes::try_from(text.as_bytes().to_vec()).unwrap()
}

/// `size` bytes that look random, the same for the same `seed`.
fn noise(size: usize, seed: u8) -> Vec<u8> {
    let mut state = u32::from(seed) | 1;
    (0..size)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

impl Host {
    fn write(&self, name: &str, writing: Writing<'_>) -> Record {
        self.client().write(key(name), writing).unwrap()
    }

    fn records(&self) -> Vec<Record> {
        self.client().records(kind()).unwrap()
    }

    /// What the record of `name` it holds says, if it holds one.
    fn value_of(&self, name: &str) -> Option<Value> {
        (self.records().into_iter())
            .find(|record| *record.key() == key(name))
            .map(|record| record.value().clone())
    }

    fn contents(&self, sha256: Sha256) -> Vec<u8> {
        let mut read = Vec::new();
        self.client().contents(sha256, &mut read).unwrap();
        read
    }

    /// Where it keeps the contents `sha256`.
    fn contents_file(&self, sha256: Sha256) -> PathBuf {
        self.dir.contents().join(sha256.to_string())
    }
}

/// Three gateways in one pool, each connected to both others.
fn three() -> (Host, Host, Host) {
    let (alpha, beta, gamma) = (
        Host::start("alpha"),
        Host::start("beta"),
        Host::start("gamma"),
    );
    beta.join(&alpha);
    gamma.join(&alpha);
    for (one, other) in [(&alpha, &beta), (&alpha, &gamma), (&beta, &gamma)] {
        one.linked(other);
    }
    (alpha, beta, gamma)
}

/// The changes to the records of [`kind`] `host` holds, read on a thread of their own so that a
/// test waits for each with a deadline.
fn follow(host: &Host) -> (Vec<Record>, Receiver<Followed>) {
    let (now, following) = host.client().follow(vec![kind()]).unwrap();
    let (sent, changes) = channel();
    std::thread::spawn(move || {
        for change in following {
            if sent.send(change.unwrap()).is_err() {
                return;
            }
        }
    });
    (now, changes)
}

#[test]
fn a_record_written_on_one_gateway_reaches_the_others_and_their_followers() {
    let (alpha, beta, gamma) = three();
    let (now, changes) = follow(&gamma);
    assert!(now.is_empty());
    let written = alpha.write("claude/settings.json", Writing::Bytes(&bytes("one")));
    assert_eq!(written.device(), alpha.device());
    assert!(written.holds());
    let told = changes.recv_timeout(WAIT).unwrap();
    assert_eq!(told, Followed::Taken(vec![written.clone()]));
    wait_until("beta holds alpha's record", || {
        beta.records() == vec![written.clone()]
    });
    assert_eq!(gamma.records(), vec![written.clone()]);

    let again = beta.write("claude/settings.json", Writing::Bytes(&bytes("one")));
    assert_eq!(again, written, "writing what's held said something new");
}

#[test]
fn the_later_record_wins_whichever_order_the_gateways_meet_them_in() {
    let alpha = Host::still("alpha");
    let beta = Host::still("beta");
    beta.join(&alpha);
    let device = Device::keeping_records();
    let to_alpha = device.join(&alpha);
    wait_until("beta holds the device", || beta.member(device.device()).is_some());
    let (to_beta, admitted) = device.call(beta.address(), device.control(), None);
    assert!(admitted.is_ok());
    let earlier = Record::signed(&device, key("a"), Value::Bytes(bytes("earlier")), 10);
    let later = Record::signed(&device, key("a"), Value::Bytes(bytes("later")), 20);
    for (control, first, second) in [(&to_alpha, &later, &earlier), (&to_beta, &earlier, &later)] {
        for record in [first, second] {
            framing::write(control, &ControlMessage::Records(vec![record.clone()])).unwrap();
        }
        let marker = Record::signed(&device, key("marker"), Value::Removed, 1);
        framing::write(control, &ControlMessage::Records(vec![marker])).unwrap();
    }
    for host in [&alpha, &beta] {
        wait_until("the marker taken", || host.value_of("marker").is_some());
        assert_eq!(host.value_of("a"), Some(Value::Bytes(bytes("later"))));
    }
}

#[test]
fn a_removal_made_while_a_gateway_was_stopped_holds_when_it_comes_back() {
    let (alpha, beta, gamma) = three();
    let skill = b"---\nname: x\n---\n";
    let written = alpha.write("claude/skills/x/SKILL.md", file_of(skill));
    let Value::Contents { sha256, .. } = *written.value() else {
        panic!("contents written as {written:?}");
    };
    wait_until("gamma holds the skill", || gamma.records() == vec![written.clone()]);
    assert_eq!(gamma.contents(sha256), skill);

    let port = gamma.address().port();
    gamma.stop();
    beta.write("claude/skills/x/SKILL.md", Writing::Removed);
    wait_until("alpha holds the removal", || {
        alpha.value_of("claude/skills/x/SKILL.md") == Some(Value::Removed)
    });
    gamma.launch(port);
    gamma.linked(&alpha);
    gamma.linked(&beta);
    gamma.write("marker", Writing::Removed);
    for host in [&alpha, &beta, &gamma] {
        wait_until("the marker everywhere", || host.value_of("marker").is_some());
        wait_until("the removal everywhere", || {
            host.value_of("claude/skills/x/SKILL.md") == Some(Value::Removed)
        });
        assert!(
            !host.contents_file(sha256).exists(),
            "{} keeps the contents of a removed record",
            host.name
        );
    }
}

#[test]
fn contents_of_a_few_mib_reach_a_gateway_that_lacks_them_in_pieces() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let plugin = noise(3 * 1024 * 1024 + 123, 7);
    assert!(plugin.len() > framing::MAX_FRAME, "the contents fit one frame");
    let written = alpha.write("claude/plugins/big.bin", file_of(&plugin));
    let sha256 = Sha256::of(&plugin);
    assert_eq!(
        *written.value(),
        Value::Contents {
            sha256,
            size: plugin.len() as u64,
            executable: false,
        }
    );
    wait_until("beta holds the record", || beta.records() == vec![written.clone()]);
    assert!(beta.contents(sha256) == plugin, "beta's contents differ");
    assert_eq!(
        std::fs::read(beta.contents_file(sha256)).unwrap().len(),
        plugin.len()
    );
}

/// The member's gateway is the test's own. It answers the call alpha makes to it on its join
/// with another wire number, so the control connection the test opens is the only one between
/// them and carries the records; then it answers alpha's fetches with other bytes, then with the
/// right ones.
#[test]
fn contents_that_dont_hash_to_their_name_are_refused() {
    let alpha = Host::still("alpha");
    let other_wire = Greeting {
        wire: WIRE + 1,
        release: release(),
    };
    let fake = FakeHost::join(&alpha, Answer::Greeting(other_wire));
    fake.answered();
    let (control, admitted) = fake.device.call(alpha.address(), fake.device.control(), None);
    assert!(admitted.is_ok());
    let right = noise(2 * 1024 * 1024, 3);
    let sha256 = Sha256::of(&right);
    let record = Record::signed(
        &*fake.device,
        key("claude/agents/a.md"),
        Value::Contents {
            sha256,
            size: right.len() as u64,
            executable: false,
        },
        10,
    );

    fake.answer(Answer::Serve(Arc::new(noise(right.len(), 4))));
    framing::write(&control, &ControlMessage::Records(vec![record.clone()])).unwrap();
    fake.answered();
    assert_eq!(alpha.value_of("claude/agents/a.md"), None);
    assert!(!alpha.contents_file(sha256).exists());

    fake.answer(Answer::Serve(Arc::new(right.clone())));
    framing::write(&control, &ControlMessage::Records(vec![record.clone()])).unwrap();
    wait_until("alpha takes the record once its contents check", || {
        alpha.records() == vec![record.clone()]
    });
    assert!(alpha.contents(sha256) == right, "alpha's contents differ");
}

#[test]
fn a_record_the_pool_doesnt_admit_is_refused() {
    let alpha = Host::still("alpha");
    let member = Device::keeping_records();
    let control = member.join(&alpha);
    let gone = Device::new();
    drop(gone.join(&alpha));
    alpha.client().remove(gone.device()).unwrap();
    let stranger = Device::new();
    let impostor = Device::claiming(member.device());
    let refused = [
        Record::signed(&stranger, key("stranger"), Value::Removed, 10),
        Record::signed(&gone, key("removed"), Value::Removed, 10),
        Record::signed(&impostor, key("forged"), Value::Removed, 10),
    ];
    let marker = Record::signed(&member, key("marker"), Value::Removed, 10);
    let mut sent = refused.to_vec();
    sent.push(marker.clone());
    framing::write(&control, &ControlMessage::Records(sent)).unwrap();
    wait_until("alpha takes the member's record", || {
        alpha.value_of("marker").is_some()
    });
    assert_eq!(alpha.records(), vec![marker]);
}

#[test]
fn records_and_contents_outlive_a_restart() {
    let alpha = Host::start("alpha");
    let small = alpha.write("account", Writing::Bytes(&bytes("someone@example.com")));
    let file = noise(64 * 1024, 9);
    let big = alpha.write("claude/CLAUDE.md", file_of(&file));
    let gone = alpha.write("claude/commands/old.md", Writing::Removed);
    let held = alpha.records();
    assert_eq!(held.len(), 3);
    for record in [&small, &big, &gone] {
        assert!(held.contains(record));
    }
    let port = alpha.address().port();
    alpha.stop();
    alpha.launch(port);
    assert_eq!(alpha.records(), held);
    assert!(alpha.contents(Sha256::of(&file)) == file, "alpha's contents differ after the restart");
}

#[test]
fn contents_no_record_names_are_deleted() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let (first, second) = (noise(1000, 1), noise(1000, 2));
    let (first_hash, second_hash) = (Sha256::of(&first), Sha256::of(&second));
    alpha.write("f", file_of(&first));
    wait_until("beta has the first", || beta.contents_file(first_hash).exists());
    alpha.write("f", file_of(&second));
    wait_until("beta has the second", || beta.contents_file(second_hash).exists());
    for host in [&alpha, &beta] {
        wait_until("the first gone", || !host.contents_file(first_hash).exists());
    }
    alpha.write("f", Writing::Removed);
    for host in [&alpha, &beta] {
        wait_until("the second gone", || !host.contents_file(second_hash).exists());
    }

    let port = alpha.address().port();
    alpha.stop();
    let stray = alpha.contents_file(Sha256::of(b"named by nothing"));
    std::fs::write(&stray, b"named by nothing").unwrap();
    let cut_short = alpha.dir.contents().join("0123456789abcdef.part");
    std::fs::write(&cut_short, b"half").unwrap();
    alpha.launch(port);
    assert!(!stray.exists(), "contents no record names outlived a start");
    assert!(!cut_short.exists(), "a write cut short outlived a start");
}

#[test]
fn a_device_removed_takes_its_records_with_it() {
    let alpha = Host::still("alpha");
    let beta = Host::still("beta");
    beta.join(&alpha);
    let device = Device::keeping_records();
    let control = device.join(&alpha);
    let beating = Beating::on(&control);
    let theirs = Record::signed(&device, key("theirs"), Value::Bytes(bytes("x")), 10);
    framing::write(&control, &ControlMessage::Records(vec![theirs.clone()])).unwrap();
    wait_until("beta holds the device's record", || {
        beta.records() == vec![theirs.clone()]
    });
    let (now, changes) = follow(&beta);
    assert_eq!(now, vec![theirs]);

    alpha.client().remove(device.device()).unwrap();
    assert_eq!(
        changes.recv_timeout(WAIT).unwrap(),
        Followed::Dropped(vec![key("theirs")])
    );
    for host in [&alpha, &beta] {
        assert!(host.records().is_empty(), "{} kept a removed device's record", host.name);
    }
    beating.stop();
}

/// The records the gateway at the other end of `control` sent on it before it answers a
/// question asked now, which it does after taking in all that came on it before.
fn records_sent(control: &TcpStream) -> Vec<Record> {
    let ask = ControlMessage::Ask {
        id: 1,
        ask: Ask::Pool,
    };
    framing::write(control, &ask).unwrap();
    let mut records = Vec::new();
    loop {
        match framing::read::<ControlMessage>(control).unwrap() {
            ControlMessage::Records(page) => records.extend(page),
            ControlMessage::Answer { id: 1, .. } => return records,
            _ => {}
        }
    }
}

/// A phone keeps none of the pool's records, so its control connection carries none: neither
/// the gateway's set as the connection opens, nor a record the gateway takes after; and the
/// records it sends are let go. A device that keeps them, on the same gateway, is sent both.
#[test]
fn a_control_connection_whose_caller_keeps_no_records_carries_none() {
    let alpha = Host::still("alpha");
    let before = alpha.write("before", Writing::Bytes(&bytes("one")));
    let phone = Device::new();
    let to_phone = phone.join(&alpha);
    let keeper = Device::keeping_records();
    let to_keeper = keeper.join(&alpha);
    assert_eq!(records_sent(&to_keeper), vec![before.clone()]);
    let after = alpha.write("after", Writing::Bytes(&bytes("two")));
    let theirs = Record::signed(&phone, key("phone"), Value::Bytes(bytes("x")), 10);
    framing::write(&to_phone, &ControlMessage::Records(vec![theirs])).unwrap();

    assert_eq!(records_sent(&to_phone), vec![], "the phone was sent records");
    assert_eq!(records_sent(&to_keeper), vec![after.clone()]);
    assert_eq!(alpha.records(), vec![after, before], "alpha took the phone's record");
}
