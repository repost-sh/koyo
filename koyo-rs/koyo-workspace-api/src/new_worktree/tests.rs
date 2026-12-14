use super::*;
use crate::cloud::{Step, Unready};
use crate::model::{Ref, Start};

#[test]
fn every_file_git_ignores_is_ticked_at_first_but_those_with_prod_in_their_name() {
    let ticked = [".env", "api/.env.prod.local", ".env.production", "prod/.env", ".envrc"]
        .map(ticked_at_first);
    assert_eq!(ticked, [true, false, false, true, true]);
}

#[test]
fn a_projects_worktrees_go_in_a_folder_named_after_it_and_cloud_says_why_it_cant_take_one() {
    let folder = folder(Path::new("/work"), Path::new("/src/koyo"));
    assert_eq!(folder, Path::new("/work/koyo"));
    assert_eq!(unready(&Readiness::Ready), None);
    let preparing = Readiness::Preparing {
        done: Vec::new(),
        step: Some(Step::Network),
    };
    assert_eq!(unready(&preparing).as_deref(), Some("Preparing for Cloud"));
    let no_incus = Readiness::NotReady {
        reason: Unready::NoIncus,
        done: Vec::new(),
        failed: None,
    };
    let said = format!("Not ready for Cloud: {}", Unready::NoIncus.why());
    assert_eq!(unready(&no_incus), Some(said));
}

#[test]
fn a_base_with_no_environment_says_so_and_the_branch_saved_with_one_is_offered() {
    let local = |branch: &str| Ref::Local {
        branch: branch.into(),
    };
    let base = local("main");
    assert_eq!(
        no_environment(&base),
        "main has no .koyo/ environment. An agent can set one up."
    );
    let environments = [local("feature"), local(ENVIRONMENT_BRANCH)];
    let offered = environment_branch(&environments);
    assert_eq!(offered, Some(&local(ENVIRONMENT_BRANCH)));
    assert_eq!(environment_offered(&offered.unwrap()), "koyo/environment has one.");
    assert_eq!(environment_branch(&environments[..1]), None);
}

#[test]
fn a_name_previews_the_branch_and_folder_the_host_makes() {
    let new = Start::NewBranch {
        base: Ref::Local {
            branch: "main".into(),
        },
        prefix: Some("me".into()),
    };
    let work = Path::new("/work/koyo");
    let shown = preview("Fix Login", &new, Some(work));
    let fix = Preview {
        branch: "me/fix-login".into(),
        folder: Some(work.join("fix-login")),
    };
    assert_eq!(shown, Some(fix));
    assert_eq!(preview("  ", &new, Some(work)), None, "nothing named yet");
    let existing = Start::Existing {
        branch: Ref::Remote {
            remote: "origin".into(),
            branch: "me/Fix-Retries".into(),
        },
    };
    let shown = preview("", &existing, None).unwrap();
    assert_eq!((shown.branch.as_str(), shown.folder), ("me/Fix-Retries", None));
}
