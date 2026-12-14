use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{Code, Head, MoveState, Reason};

use crate::{Host, failure, git, until};

const ELSEWHERE: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

fn elsewhere() -> DeviceId {
    ELSEWHERE.parse().unwrap()
}

#[test]
fn a_host_whose_chats_or_gateway_cant_be_reached_moves_nothing_and_its_worktree_stays() {
    let host = Host::new();
    let app = host.repo("app");
    let fix = host.root.join("fix");
    git(
        &app,
        &["worktree", "add", "-b", "fix", fix.to_str().unwrap()],
    );
    std::fs::write(fix.join("README.md"), "changed").unwrap();
    let status = git(&fix, &["status", "--porcelain"]);
    let listed = host.client().add_project(&app).unwrap().worktrees;
    let worktree = listed.iter().find(|worktree| worktree.path == fix).unwrap();
    assert_eq!((worktree.moves, &worktree.moving), (0, &None));

    let asked = host.client().ask_move(&app, &worktree.id);
    assert_eq!(failure(asked.unwrap_err()), Code::Internal, "no pool to ask");

    let unheld = host
        .client()
        .start_move(&app, &worktree.id, elsewhere(), Vec::new());
    assert_eq!(failure(unheld.unwrap_err()), Code::Internal);
    let _agents = host.agent_host();
    let (notices, _following) = host.client().follow_worktrees(&app).unwrap();
    host.client()
        .start_move(&app, &worktree.id, elsewhere(), Vec::new())
        .unwrap();
    let failed = until(&notices, |followed| {
        (followed.worktrees.iter()).any(|listed| {
            listed.id == worktree.id
                && listed.moving.as_ref().map(|moving| &moving.state)
                    == Some(&MoveState::Failed {
                        reason: Reason::Offline,
                    })
        })
    });
    let still = (failed.worktrees.iter())
        .find(|listed| listed.id == worktree.id)
        .unwrap();
    assert_eq!(
        (&still.path, &still.head, still.moves),
        (&fix, &Head::Branch("fix".into()), 0)
    );
    assert_eq!(git(&fix, &["status", "--porcelain"]), status);
    assert_eq!(git(&app, &["for-each-ref", "refs/koyo"]), "");
    let cancelled = host.client().cancel_move(&app, &worktree.id);
    assert_eq!(failure(cancelled.unwrap_err()), Code::NotFound);
}

#[test]
#[cfg(not(target_os = "linux"))]
fn a_host_says_how_a_worktree_would_arrive_and_follows_and_settles_no_move_it_never_had() {
    use crossbeam_channel::RecvTimeoutError;
    use koyo_workspace_control::{Checked, MoveId, Reception, Settled};

    use crate::WAIT;
    let host = Host::new();
    let app = host.clone("app");
    let project = host.client().add_project(&app).unwrap().project;
    let worktree = koyo_workspace_control::WorktreeId("from-elsewhere".into());
    let tip = git(&app, &["rev-parse", "origin/shared"]);
    git(&app, &["branch", "shared", "origin/shared"]);
    let check = |branch: &str| {
        host.client()
            .check_move(&project.key, &worktree, branch, false)
            .unwrap()
    };
    assert_eq!(check("new"), Checked::First { tip: None });
    assert_eq!(
        check("shared"),
        Checked::First {
            tip: Some(tip.trim().to_owned())
        }
    );
    assert_eq!(
        check("main"),
        Checked::Refused {
            reason: Reason::BranchOpen
        }
    );
    let unknown = koyo_workspace_control::Key::Minted { id: "none".into() };
    let checked = host.client().check_move(&unknown, &worktree, "main", false);
    assert_eq!(checked.unwrap(), Checked::First { tip: None });

    let never = MoveId("never".into());
    let (states, _following) = host.client().follow_reception(&never).unwrap();
    let unknown = Reception::Failed {
        detail: "It isn't arriving there.".into(),
    };
    assert_eq!(states.recv_timeout(WAIT), Ok(unknown));
    let ended = states.recv_timeout(WAIT);
    assert_eq!(ended, Err(RecvTimeoutError::Disconnected), "the follow went on");
    let settled = host.client().settle_move(&never, &worktree, 0).unwrap();
    assert_eq!(settled, Settled { whole: false });
    assert_eq!(
        failure(host.client().turn_over(&never).unwrap_err()),
        Code::NotFound
    );
    let discarded = host.client().discard_parked_changes(&project.key, &worktree);
    assert_eq!(failure(discarded.unwrap_err()), Code::NotFound);
}
