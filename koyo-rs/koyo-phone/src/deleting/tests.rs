use koyo_term_api::Status;
use koyo_workspace_api::{Head, Terminal};

use super::*;

#[test]
fn deleting_says_what_it_loses_in_the_macs_words_and_takes_the_branch_only_when_nothing_goes() {
    let (mini, studio) = (DeviceId::from_bytes([2; 32]), DeviceId::from_bytes([3; 32]));
    let inspected = Inspected {
        loss: Loss {
            head: Head::Branch("side".into()),
            tip: "1111".into(),
            changes: vec!["README.md".into()],
            ignored: vec!["target/".into()],
            unmerged: 0,
            made_here: true,
        },
        terminals: vec![Terminal {
            title: "server".into(),
            status: Status::Running,
            reason: "command running".into(),
            chat: None,
        }],
    };
    let copies = Copies {
        parked: vec![mini],
        owed: vec![studio],
    };
    let named = |device: &DeviceId| {
        Named::as_is(if *device == mini { "mini" } else { "studio" })
    };
    let deleting = said_of(inspected, &copies, named);
    assert!(deleting.delete_branch, "its branch goes along, as nothing goes with it");
    assert_eq!(
        deleting.said,
        Said {
            changes: "1 uncommitted change is lost".into(),
            files: vec!["README.md".into()],
            more: None,
            commits: None,
            ignored: Some("Ignored files go too: target/".into()),
            terminals: Some("Its terminal stops: server (running, command running)".into()),
            copies: vec![
                "Its copy on mini goes too.".into(),
                "studio is offline. Its copy goes when it's back.".into(),
            ],
            branch: Some(BranchNote {
                name: "side".into(),
                note: "Every commit on it is on another branch too.".into(),
                warns: false,
            }),
        }
    );
}
