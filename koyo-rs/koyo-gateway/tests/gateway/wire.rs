//! Versions (`docs/remote.md` 5.5): a hello of another wire number is answered with this side's
//! number and release, in the form every number keeps, and nothing more; and a member whose
//! gateway speaks another number is shown behind, or this side behind it, until a call agrees.

use std::io::Read as _;
use std::net::TcpStream;

use koyo_gateway_control::{
    Behind, Challenge, DeviceId, Greeting, Hello, Intent, Release, Snapshot, WIRE, framing,
};

use super::by_hand::{Answer, Device, FakeHost};
use super::{Feed, Host, member_in};

fn named(text: &str) -> Release {
    text.parse().unwrap()
}

#[test]
fn a_hello_of_another_wire_number_is_told_the_release_this_side_speaks() {
    let alpha = Host::start("alpha");
    let ours = Greeting::this(&named(env!("CARGO_PKG_VERSION")));
    for (wire, release) in [(WIRE + 1, "99.0"), (0, "0.0.1")] {
        let mut stream = TcpStream::connect(alpha.address()).unwrap();
        framing::write(
            &stream,
            &Hello {
                wire,
                release: named(release),
                key: DeviceId::from_bytes([7; 32]),
                challenge: Challenge::from_bytes([0; 32]),
                intent: Intent::Control {
                    keeps_records: false,
                },
                entry: Device::new().says(None, 1),
            },
        )
        .unwrap();
        let answer: Greeting = framing::read(&stream).unwrap();
        assert_eq!(answer, ours);
        assert_eq!(stream.read(&mut [0u8; 16]).unwrap(), 0, "the call went on");
        let caller = Greeting {
            wire,
            release: named(release),
        };
        let told = Behind::between(&caller, &answer).unwrap().to_string();
        if wire > WIRE {
            assert_eq!(told, "That device needs Koyo 99.0 or later.");
        } else {
            assert_eq!(told, format!("Needs Koyo {} or later.", ours.release));
        }
    }
    assert_eq!(alpha.members().len(), 1);
}

fn behind(snapshot: &Snapshot, device: DeviceId) -> Option<Behind> {
    member_in(snapshot, device).and_then(|member| member.behind.clone())
}

#[test]
fn a_member_on_another_wire_number_is_shown_behind_until_a_call_agrees() {
    let alpha = Host::start("alpha");
    let mut feed = Feed::of(&alpha);
    let member = FakeHost::join(
        &alpha,
        Answer::Greeting(Greeting {
            wire: WIRE + 1,
            release: named("99.0"),
        }),
    );
    let key = member.key();

    let this_behind = Some(Behind::ThisDevice {
        needs: named("99.0"),
    });
    feed.until("alpha behind the member", |snapshot| {
        behind(snapshot, key) == this_behind
    });
    assert_eq!(alpha.member(key).unwrap().behind, this_behind);

    member.answer(Answer::Greeting(Greeting {
        wire: WIRE - 1,
        release: named("0.1"),
    }));
    let that_behind = Some(Behind::ThatDevice {
        needs: named(env!("CARGO_PKG_VERSION")),
    });
    feed.until("the member behind alpha", |snapshot| {
        behind(snapshot, key) == that_behind
    });
    assert_eq!(alpha.member(key).unwrap().behind, that_behind);

    member.answer(Answer::Admit);
    feed.until("a call that agrees", |snapshot| {
        member_in(snapshot, key).is_some_and(|member| member.behind.is_none())
    });
    assert_eq!(alpha.member(key).unwrap().behind, None);
}
