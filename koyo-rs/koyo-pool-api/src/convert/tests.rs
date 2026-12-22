//! Each value reads back as it was written on the wire: into its message, encoded and decoded as
//! the wire carries it, and out of it again; and the largest pool and the largest page of records
//! go in one message with room to spare under the 4 MiB a gateway's services decode at most.

use std::fmt::Debug;
use std::net::SocketAddr;

use koyo_proto::pool::v1 as pb;
use prost::Message as _;

use super::{refusal, refused};
use crate::contents::Sha256;
use crate::device::{DeviceId, KeyPair, Signer as _, random};
use crate::failure::{ErrorCode, Failure};
use crate::pool::tests::{build, describing};
use crate::pool::{Entry, MAX_KEYS, Pool};
use crate::records::{Bytes, Key, KeyName, Kind, MAX_VALUE, PAGE, Record, Value};
use crate::system::System;
use crate::text::{Build, Name};
use crate::update::{Artifact, Daemon, Outcome, Request, Step, Terminal};

/// The most a gateway's services decode of a message: tonic's default.
const DECODED_AT_MOST: usize = 4 * 1024 * 1024;

/// `value`, written into its message `P` and read back from the bytes the wire carries, is as it
/// was: what those bytes are.
fn on_the_wire<T, P>(value: &T) -> Vec<u8>
where
    T: Clone + PartialEq + Debug + Into<P> + TryFrom<P>,
    <T as TryFrom<P>>::Error: Debug,
    P: prost::Message + Default,
{
    let message: P = value.clone().into();
    let bytes = message.encode_to_vec();
    assert_eq!(
        &T::try_from(P::decode(bytes.as_slice()).unwrap()).unwrap(),
        value
    );
    bytes
}

/// The `n`th of many made-up keys.
fn numbered(n: usize) -> DeviceId {
    let mut key = [0xee; 32];
    key[..8].copy_from_slice(&n.to_le_bytes());
    DeviceId::from_bytes(key)
}

fn device() -> KeyPair {
    KeyPair::from_seed(&random().unwrap()).unwrap()
}

#[test]
fn a_pool_its_entries_and_their_builds_read_back_as_written() {
    let (mac, phone) = (device(), device());
    let v6 = Some("[fd7a:115c:a1e0::1]:6278".parse::<SocketAddr>().unwrap());
    let mut pool = Pool::of_one(
        mac.device(),
        Entry::signed(&mac, describing("studio", v6, System::MacOs), 9),
    );
    let said = Entry::signed(&phone, describing("Felipe’s iPhone", None, System::Ios), 10);
    pool.see(phone.device(), said.clone(), &|_| true).unwrap();
    pool.remove(numbered(1)).unwrap();
    on_the_wire::<_, pb::Pool>(&pool);
    let read = Entry::try_from(pb::Entry::from(said.clone())).unwrap();
    assert!(
        read.holds_for(&phone.device(), &|_| true),
        "the signature reads back as signed"
    );
    on_the_wire::<_, pb::Build>(&build('c'));
    for (field, broken) in [
        (
            "system",
            pb::Entry {
                system: 0,
                ..said.clone().into()
            },
        ),
        (
            "build",
            pb::Entry {
                build: None,
                ..said.clone().into()
            },
        ),
        (
            "address",
            pb::Entry {
                address: Some("phone".into()),
                ..said.clone().into()
            },
        ),
        (
            "signature",
            pb::Entry {
                signature: vec![0; 63].into(),
                ..said.clone().into()
            },
        ),
        (
            "commit",
            pb::Entry {
                build: Some(pb::Build {
                    commit: "HEAD".into(),
                    ..build('c').into()
                }),
                ..said.into()
            },
        ),
    ] {
        assert!(
            Entry::try_from(broken).is_err(),
            "an entry with no good {field} was read"
        );
    }
    let twice = pb::Pool {
        added: [
            pb::Pool::from(pool.clone()).added,
            pb::Pool::from(pool).added,
        ]
        .concat(),
        removed: Vec::new(),
    };
    assert!(
        Pool::try_from(twice).is_err(),
        "a device added twice was read"
    );
}

#[test]
fn the_largest_pool_goes_in_one_message_with_room_to_spare() {
    let signer = device();
    let address = SocketAddr::from(([0xffff; 8], u16::MAX));
    let mut description = describing("x", Some(address), System::MacOs);
    description.name = "x".repeat(Name::MAX).parse::<Name>().unwrap();
    description.build = Build {
        release: "9".repeat(crate::text::Release::MAX).parse().unwrap(),
        commit: "f".repeat(64).parse().unwrap(),
    };
    let entry = Entry::signed(&signer, description, u64::MAX);
    let mut pool = Pool::default();
    for device in (0..MAX_KEYS).map(numbered) {
        pool.added.insert(device, entry.clone());
        pool.removed.insert(device);
    }
    assert_eq!(pool.keys(), MAX_KEYS);
    let bytes = on_the_wire::<_, pb::Pool>(&pool);
    let opening = pb::ExchangeRequest {
        kind: Some(pb::exchange_request::Kind::Opening(pb::Opening {
            pool: Some(pool.into()),
            keeps_records: true,
        })),
    };
    let len = opening.encoded_len().max(bytes.len());
    assert!(
        len <= DECODED_AT_MOST / 4,
        "the largest pool takes {len} bytes"
    );
}

#[test]
fn a_record_its_key_and_its_value_read_back_as_written() {
    let one = device();
    let key = |name: &str| Key {
        kind: "file".parse().unwrap(),
        name: name.parse().unwrap(),
    };
    for value in [
        Value::Removed,
        Value::Bytes(Bytes::try_from(b"token".to_vec()).unwrap()),
        Value::Contents {
            sha256: Sha256::of(b"skill"),
            size: 5,
            executable: true,
        },
    ] {
        let record = Record::signed(&one, key("claude/skills/x/SKILL.md"), value, 42);
        on_the_wire::<_, pb::Record>(&record);
        assert!(Record::try_from(pb::Record::from(record)).unwrap().holds());
    }
    let over = pb::Value {
        kind: Some(pb::value::Kind::Bytes(vec![0; MAX_VALUE + 1].into())),
    };
    assert!(
        Value::try_from(over).is_err(),
        "a value past its most was read"
    );
    let unbounded = pb::Key {
        kind: "two\nlines".into(),
        name: "x".into(),
    };
    assert!(Key::try_from(unbounded).is_err());
}

#[test]
fn the_largest_page_of_records_goes_in_one_message_with_room_to_spare() {
    let one = device();
    let largest: Vec<Record> = (0..PAGE)
        .map(|n| {
            let mut name = format!("{n:04}");
            name.push_str(&"x".repeat(KeyName::MAX - name.len()));
            let key = Key {
                kind: "k".repeat(Kind::MAX).parse().unwrap(),
                name: name.parse().unwrap(),
            };
            let value = Value::Bytes(Bytes::try_from(vec![0xff; MAX_VALUE]).unwrap());
            Record::signed(&one, key, value, u64::MAX)
        })
        .collect();
    let page = pb::RecordsPage {
        records: largest.iter().cloned().map(Into::into).collect(),
        last: true,
    };
    let carried = pb::RecordsPage::decode(page.encode_to_vec().as_slice()).unwrap();
    let read: Vec<Record> = (carried.records.into_iter())
        .map(|record| Record::try_from(record).unwrap())
        .collect();
    assert_eq!(read, largest);
    let len = page.encoded_len();
    assert!(
        len <= DECODED_AT_MOST / 4,
        "a page of the largest records is {len} bytes"
    );
}

#[test]
fn an_update_s_steps_and_ends_read_back_as_written() {
    for step in [
        Step::Downloading { received: 7, of: 9 },
        Step::Checking,
        Step::Unpacking,
        Step::Installing,
        Step::Installed,
        Step::Restarting(Daemon::Terminals),
        Step::Restarting(Daemon::Chats),
        Step::Restarting(Daemon::Workspace),
        Step::Restarting(Daemon::Gateway),
    ] {
        on_the_wire::<_, pb::Step>(&step);
    }
    let held = Outcome::Held {
        terminals: vec![Terminal {
            title: "server".into(),
            folder: "/work/web".into(),
        }],
        chats: vec!["Fix the login".into()],
    };
    for outcome in [
        Outcome::Updated,
        Outcome::Current,
        held,
        Outcome::Failed("no disk".into()),
    ] {
        on_the_wire::<_, pb::Outcome>(&outcome);
    }
    let artifact = Artifact {
        target: "aarch64-unknown-linux-gnu".into(),
        address: "https://example.com/1.9.0".into(),
        sha256: "ab".repeat(32),
        bytes: 1 << 26,
    };
    on_the_wire::<_, pb::Artifact>(&artifact);
    on_the_wire::<_, pb::UpdateRequest>(&Request {
        build: build('a'),
        artifacts: vec![artifact],
        end_terminals: true,
    });
    let unknown = pb::Step {
        kind: Some(pb::step::Kind::Restarting(99)),
    };
    assert!(Step::try_from(unknown).is_err());
}

#[test]
fn a_refusal_reads_back_as_the_failure_it_was() {
    let failures = [
        Failure::new(ErrorCode::CodeRefused, "That code didn't work."),
        Failure::new(ErrorCode::WrongKey { found: numbered(3) }, "set up again"),
        Failure::new(
            ErrorCode::Unreachable {
                address: "100.64.0.2:6278".parse().unwrap(),
            },
            "off",
        ),
        Failure::new(
            ErrorCode::ServiceDown {
                package: "koyo.term.v1".into(),
            },
            "termd is down",
        ),
        Failure::new(ErrorCode::PoolFull, "full"),
    ];
    for failure in &failures {
        assert_eq!(&refused(&refusal(failure)), failure);
    }
    assert_eq!(refusal(&failures[0]).code(), tonic::Code::PermissionDenied);
    assert_eq!(refusal(&failures[2]).code(), tonic::Code::Unavailable);
    assert!(failures[2].retryable && !failures[0].retryable);
    let bare = refused(&tonic::Status::internal("it broke"));
    assert_eq!(
        (bare.code, bare.message.as_str()),
        (ErrorCode::Internal, "it broke")
    );
}

#[test]
fn what_a_gateway_says_of_itself_reads_back_as_written() {
    use koyo_proto::gateway::v1 as gw;

    use crate::local::{Admitted, Code, CodeId, Listening, Member, Snapshot, Status};

    let at: SocketAddr = "100.64.0.1:6278".parse().unwrap();
    for listening in [
        Listening::At(vec![at, "[fd7a:115c:a1e0::1]:6278".parse().unwrap()]),
        Listening::Absent,
        Listening::Failed("the port is taken".into()),
        Listening::Off,
    ] {
        on_the_wire::<_, gw::Listening>(&listening);
    }
    let status = Status {
        device: numbered(1),
        name: "studio".into(),
        listening: Listening::At(vec![at]),
        stay_awake: Some(true),
    };
    let member = |n, address| Member {
        device: numbered(n),
        name: format!("device {n}"),
        address,
        system: System::Ios,
        build: build('b'),
        connected: n % 2 == 0,
        this_device: n == 1,
    };
    let snapshot = Snapshot {
        status,
        members: vec![member(1, Some(at)), member(2, None)],
        joins: 3,
        admitted: vec![Admitted {
            code: CodeId(7),
            device: numbered(2),
            joined: true,
        }],
        code: Some(CodeId(8)),
    };
    on_the_wire::<_, gw::FollowGatewayResponse>(&snapshot);
    on_the_wire::<_, gw::FollowGatewayResponse>(&Snapshot {
        code: None,
        ..snapshot
    });
    on_the_wire::<_, gw::Code>(&Code {
        id: CodeId(9),
        address: at,
        secret: "48219937".parse().unwrap(),
        lifetime: std::time::Duration::from_secs(300),
    });
}

/// A terminal a host of a build before says is in the way of an update, by its name, field 1 as
/// its wire said it then, reads as what it's called.
#[test]
fn a_terminal_an_older_host_names_reads_as_what_its_called() {
    let said_before = b"\x0a\x08pnpm dev\x12\x02/w";
    let read = Terminal::from(pb::Terminal::decode(said_before.as_slice()).unwrap());
    assert_eq!((read.title.as_str(), read.folder.as_str()), ("pnpm dev", "/w"));
}
