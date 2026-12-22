//! The pool's records across gateways (`docs/hosts.md` 5.2), carried by the exchange both ways: a
//! record written on one reaches the others and those following them; the later of two wins
//! whichever order they meet in; a removal holds against an older value a gateway comes back
//! with; contents of a few MiB reach a gateway that lacks them, fetched in pieces and checked
//! against their hash; a record the pool doesn't admit is refused; records and contents outlive a
//! restart; contents no record names are deleted; a device removed takes its records with it; and
//! an exchange whose caller keeps no records, as a phone's, carries none either way.

use koyo_gateway_control::{
    Bytes, DeviceId, Key, KeyPair, Kind, Record, Sha256, Signature, Signer, Value, random,
};

use super::by_hand::{Device, Exchange, Heard};
use super::fake::FakeHost;
use super::local::{Followed, Writing};
use super::{Host, WAIT, wait_until};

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
        self.client().records(&kind()).unwrap()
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
    fn contents_file(&self, sha256: Sha256) -> std::path::PathBuf {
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

/// A signer that says it is `claims`, a device whose key it doesn't hold.
struct Impostor {
    claims: DeviceId,
    key: KeyPair,
}

impl Signer for Impostor {
    fn device(&self) -> DeviceId {
        self.claims
    }

    fn sign(&self, message: &[u8]) -> Signature {
        self.key.sign(message)
    }
}

#[test]
fn a_record_written_on_one_gateway_reaches_the_others_and_their_followers() {
    let (alpha, beta, gamma) = three();
    let (now, changes) = gamma.client().follow(&[kind()]).unwrap();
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
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let device = Device::keeping_records();
    device.join(&alpha);
    wait_until("beta holds the device", || {
        beta.member(device.device()).is_some()
    });
    let earlier = Record::signed(&device, key("a"), Value::Bytes(bytes("earlier")), 10);
    let later = Record::signed(&device, key("a"), Value::Bytes(bytes("later")), 20);
    for (host, first, second) in [(&alpha, &later, &earlier), (&beta, &earlier, &later)] {
        let exchange = device.exchange(host);
        exchange.opening(true);
        for record in [first, second] {
            exchange.send_records(vec![record.clone()]);
        }
        exchange.send_records(vec![Record::signed(
            &device,
            key("marker"),
            Value::Removed,
            1,
        )]);
        wait_until("the marker taken", || host.value_of("marker").is_some());
    }
    for host in [&alpha, &beta] {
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
    wait_until("gamma holds the skill", || {
        gamma.records() == vec![written.clone()]
    });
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
        wait_until("the marker everywhere", || {
            host.value_of("marker").is_some()
        });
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
    wait_until("beta holds the record", || {
        beta.records() == vec![written.clone()]
    });
    assert!(beta.contents(sha256) == plugin, "beta's contents differ");
    assert_eq!(
        std::fs::read(beta.contents_file(sha256)).unwrap().len(),
        plugin.len()
    );
}

/// The member's gateway is the test's own: it answers alpha's read of the contents a record names
/// with other bytes, so the record isn't taken; a later record of the key, whose contents it
/// sends as they are, is.
#[test]
fn contents_that_dont_hash_to_their_name_are_refused() {
    let alpha = Host::start("alpha");
    let (wrong, right) = (noise(2 * 1024 * 1024, 3), noise(2 * 1024 * 1024, 5));
    let fake = FakeHost::join(&alpha, noise(wrong.len(), 4));
    let names = |contents: &[u8], at| {
        let value = Value::Contents {
            sha256: Sha256::of(contents),
            size: contents.len() as u64,
            executable: false,
        };
        Record::signed(&fake.device, key("claude/agents/a.md"), value, at)
    };
    let exchange = fake.device.exchange(&alpha);
    exchange.opening(true);
    exchange.send_records(vec![names(&wrong, 10)]);
    fake.read();
    fake.serve(right.clone());
    let later = names(&right, 20);
    exchange.send_records(vec![later.clone()]);
    wait_until(
        "alpha takes the later record once its contents check",
        || alpha.records() == vec![later.clone()],
    );
    assert!(
        alpha.contents(Sha256::of(&right)) == right,
        "alpha's contents differ"
    );
    assert!(
        !alpha.contents_file(Sha256::of(&wrong)).exists(),
        "alpha kept contents that didn't hash to their name"
    );
}

#[test]
fn a_record_the_pool_doesnt_admit_is_refused() {
    let alpha = Host::start("alpha");
    let member = Device::keeping_records();
    member.join(&alpha);
    let gone = Device::new();
    gone.join(&alpha);
    alpha.client().remove(gone.device()).unwrap();
    let stranger = Device::new();
    let impostor = Impostor {
        claims: member.device(),
        key: KeyPair::from_seed(&random().unwrap()).unwrap(),
    };
    let mut sent = vec![
        Record::signed(&stranger, key("stranger"), Value::Removed, 10),
        Record::signed(&gone, key("removed"), Value::Removed, 10),
        Record::signed(&impostor, key("forged"), Value::Removed, 10),
    ];
    let marker = Record::signed(&member, key("marker"), Value::Removed, 10);
    sent.push(marker.clone());
    let exchange = member.exchange(&alpha);
    exchange.opening(true);
    exchange.send_records(sent);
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
    assert!(
        alpha.contents(Sha256::of(&file)) == file,
        "alpha's contents differ after the restart"
    );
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
    wait_until("beta has the first", || {
        beta.contents_file(first_hash).exists()
    });
    alpha.write("f", file_of(&second));
    wait_until("beta has the second", || {
        beta.contents_file(second_hash).exists()
    });
    for host in [&alpha, &beta] {
        wait_until("the first gone", || {
            !host.contents_file(first_hash).exists()
        });
    }
    alpha.write("f", Writing::Removed);
    for host in [&alpha, &beta] {
        wait_until("the second gone", || {
            !host.contents_file(second_hash).exists()
        });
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
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let device = Device::keeping_records();
    device.join(&alpha);
    let exchange = device.exchange(&alpha);
    exchange.opening(true);
    let theirs = Record::signed(&device, key("theirs"), Value::Bytes(bytes("x")), 10);
    exchange.send_records(vec![theirs.clone()]);
    wait_until("beta holds the device's record", || {
        beta.records() == vec![theirs.clone()]
    });
    let (now, changes) = beta.client().follow(&[kind()]).unwrap();
    assert_eq!(now, vec![theirs]);

    alpha.client().remove(device.device()).unwrap();
    assert_eq!(
        changes.recv_timeout(WAIT).unwrap(),
        Followed::Dropped(vec![key("theirs")])
    );
    for host in [&alpha, &beta] {
        assert!(
            host.records().is_empty(),
            "{} kept a removed device's record",
            host.name
        );
    }
}

/// The records `exchange` carried until the host's word that `marker` joined.
fn records_until(exchange: &Exchange, marker: DeviceId) -> Vec<Record> {
    let mut records = Vec::new();
    loop {
        match exchange.next() {
            Heard::Records { records: page, .. } => records.extend(page),
            Heard::Pool(pool) if pool.is_member(&marker) => return records,
            Heard::Pool(_) | Heard::AppStarted => {}
            Heard::Ended(ended) => panic!("the exchange ended: {ended:?}"),
        }
    }
}

/// A phone keeps none of the pool's records, so its exchange carries none: neither the
/// gateway's set as it opens, nor a record the gateway takes after; and the records it sends are
/// let go. A device that keeps them, on the same gateway, is sent both.
#[test]
fn an_exchange_whose_caller_keeps_no_records_carries_none() {
    let alpha = Host::start("alpha");
    let before = alpha.write("before", Writing::Bytes(&bytes("one")));
    let phone = Device::new();
    phone.join(&alpha);
    let to_phone = phone.exchange(&alpha);
    assert_eq!(to_phone.opening(false).1, vec![]);
    let keeper = Device::keeping_records();
    keeper.join(&alpha);
    let to_keeper = keeper.exchange(&alpha);
    assert_eq!(to_keeper.opening(true).1, vec![before.clone()]);
    let after = alpha.write("after", Writing::Bytes(&bytes("two")));
    let theirs = Record::signed(&phone, key("phone"), Value::Bytes(bytes("x")), 10);
    to_phone.send_records(vec![theirs]);
    let marker = Device::new();
    marker.join(&alpha);

    assert_eq!(
        records_until(&to_phone, marker.device()),
        vec![],
        "the phone was sent records"
    );
    assert_eq!(
        records_until(&to_keeper, marker.device()),
        vec![after.clone()]
    );
    assert_eq!(
        alpha.records(),
        vec![after, before],
        "alpha took the phone's record"
    );
}
