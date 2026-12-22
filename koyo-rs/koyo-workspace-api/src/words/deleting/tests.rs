use koyo_chat_api::harness::Harness;

use super::*;

fn loss(head: Head, changes: usize, ignored: usize, unmerged: usize) -> Loss {
    Loss {
        head,
        tip: "1111".into(),
        changes: (0..changes).map(|at| format!("src/{at}.rs")).collect(),
        ignored: (0..ignored).map(|at| format!("out{at}/")).collect(),
        unmerged,
        made_here: true,
    }
}

#[test]
fn the_copies_parked_elsewhere_go_too_and_an_offline_host_loses_its_copy_when_back() {
    let key = |byte| DeviceId::from_bytes([byte; 32]);
    let (this, mini, buildbox) = (key(1), key(2), key(3));
    let named = |device: &DeviceId| match device {
        device if *device == this => Named {
            within: "this Mac".into(),
            starting: "This Mac".into(),
        },
        device if *device == mini => Named::as_is("mini"),
        _ => Named::as_is("buildbox"),
    };
    let said = |copies: Copies| super::copies(&copies, named);

    let none = Copies {
        parked: Vec::new(),
        owed: Vec::new(),
    };
    assert!(said(none).is_empty());
    let both = Copies {
        parked: vec![this, mini],
        owed: vec![buildbox],
    };
    assert_eq!(
        said(both),
        [
            "Its copies on this Mac and mini go too.",
            "buildbox is offline. Its copy goes when it's back.",
        ]
    );
    let one = Copies {
        parked: vec![buildbox],
        owed: vec![mini, buildbox],
    };
    assert_eq!(
        said(one),
        [
            "Its copy on buildbox goes too.",
            "mini and buildbox are offline. Their copies go when they're back.",
        ]
    );
}

#[test]
fn what_deleting_loses_is_said_and_the_branch_goes_along_only_when_nothing_goes_with_it() {
    let clean = loss(Head::Branch("fix".into()), 0, 0, 0);
    assert_eq!(changes(&clean), "Nothing uncommitted is lost.");
    assert_eq!((commits(&clean), ignored(&clean)), (None, None));
    assert!(deletes_branch(&clean));
    assert!(!deletes_branch(&Loss { made_here: false, ..clean }), "checked out, kept");

    let dirty = loss(Head::Detached("2222".into()), 8, 5, 2);
    assert_eq!(changes(&dirty), "8 uncommitted changes are lost");
    assert_eq!(listed_changes(&dirty).len(), LISTED_CHANGES);
    assert_eq!(unlisted_changes(&dirty).as_deref(), Some("and 2 more"));
    assert_eq!(commits(&dirty).as_deref(), Some("2 commits on no branch are lost"));
    let names = "Ignored files go too: out0/, out1/, out2/ and 2 more";
    assert_eq!(ignored(&dirty).as_deref(), Some(names));
    assert!(!deletes_branch(&dirty), "its commits on no other branch");
    let running = |title: &str, status| Terminal {
        title: title.into(),
        status,
        reason: String::new(),
        chat: None,
    };
    let stopping = [
        running("pnpm dev", koyo_term_api::Status::Running),
        running("zsh", koyo_term_api::Status::Prompt),
    ];
    assert_eq!(
        terminals(&stopping).as_deref(),
        Some("Its 2 terminals stop: pnpm dev (running), zsh (at the prompt)")
    );
}

#[test]
fn a_chats_terminal_is_named_by_its_harness() {
    let terminal = |chat: Option<Harness>| Terminal {
        title: "claude".into(),
        status: koyo_term_api::Status::Running,
        reason: String::new(),
        chat,
    };
    assert_eq!(super::terminal(&terminal(None)), "claude (running)");
    assert_eq!(super::terminal(&terminal(Some(Harness::Claude))), "Claude Code (running)");
    assert_eq!(super::terminal(&terminal(Some(Harness::Opencode))), "OpenCode (running)");
}

#[test]
fn the_note_under_delete_branch_warns_of_commits_on_no_other_branch() {
    let note = |unmerged, made_here| {
        branch_note(&Loss {
            unmerged,
            made_here,
            ..loss(Head::Branch("fix".into()), 0, 0, 0)
        })
    };
    let said = |text: &str, warns| (text.to_owned(), warns);
    assert_eq!(note(0, true), said("Every commit on it is on another branch too.", false));
    assert_eq!(note(0, false), said("It was here before the worktree.", false));
    assert_eq!(note(1, false), said("Its last commit is on no other branch.", true));
    assert_eq!(note(3, true), said("3 of its commits are on no other branch.", true));
}
