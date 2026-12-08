//! **Move to**'s hosts when the work's host or a destination is behind the other, as this Mac's
//! devices list says it (`docs/hosts.md` 4.6).

use gpui_kit::TestAppContext;
use koyo_gateway_control::{Behind, DeviceId};

use super::destinations;
use crate::hosts::{self, Member};
use crate::place::HostId;
use crate::test_support::init;

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

#[gpui_kit::test]
fn move_to_says_whether_the_destination_or_the_work_s_host_needs_a_newer_koyo(
    cx: &mut TestAppContext,
) {
    cx.update(init);
    let key = |byte| DeviceId::from_bytes([byte; 32]);
    let (studio, lab) = (key(4), key(6));
    let stands = |key, name, behind| Member {
        behind: Some(behind),
        ..Member::unreachable(key, name)
    };
    let release = |release: &str| release.parse().unwrap();
    let older = Behind::ThatDevice {
        needs: release("1.9"),
    };
    let newer = Behind::ThisDevice {
        needs: release("2.0"),
    };
    let members = vec![
        Member::unreachable(BUILDBOX, "buildbox"),
        stands(studio, "studio", older),
        stands(lab, "lab", newer),
    ];
    cx.update(|cx| hosts::follow_pool(cx, Some((THIS, "Mac".to_owned())), members));
    let from = |host| cx.read(|cx| destinations(&host, cx));
    let why = |words: &str| Some(words.to_owned());
    let (this, buildbox, lab, studio) = (
        HostId::This,
        HostId::Member(BUILDBOX),
        HostId::Member(lab),
        HostId::Member(studio),
    );
    assert_eq!(
        from(this),
        [
            (buildbox, None),
            (lab, why("This Mac needs Koyo 2.0 or later")),
            (studio, why("Needs Koyo 1.9 or later")),
        ]
    );
    assert_eq!(
        from(studio),
        [
            (this, why("studio needs Koyo 1.9 or later")),
            (buildbox, why("studio needs Koyo 1.9 or later")),
            (lab, why("studio needs Koyo 2.0 or later")),
        ],
        "the work's host behind each"
    );
    assert_eq!(
        from(lab),
        [
            (this, why("Needs Koyo 2.0 or later")),
            (buildbox, why("Needs Koyo 2.0 or later")),
            (studio, why("Needs Koyo 2.0 or later")),
        ],
        "each behind the work's host"
    );
    assert_eq!(
        from(buildbox),
        [
            (this, None),
            (lab, why("buildbox needs Koyo 2.0 or later")),
            (studio, why("Needs Koyo 1.9 or later")),
        ]
    );
}
