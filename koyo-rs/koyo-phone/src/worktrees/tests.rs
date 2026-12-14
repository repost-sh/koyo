use koyo_gateway_wire::System;
use koyo_workspace_api::{Cloud, OfferedFile as Offering, Readiness, Unready};

use super::*;

fn local(branch: &str) -> Ref {
    Ref::Local {
        branch: branch.into(),
    }
}

#[test]
fn new_worktree_says_which_bases_cloud_makes_none_from_and_offers_the_one_saved_with_one() {
    let host = workspace::Bases {
        branches: vec![local("main"), local("koyo/environment")],
        default: Some(local("main")),
        prefix: Some("me".into()),
        environments: vec![local("koyo/environment")],
        folder: "/work/koyo".into(),
    };
    let said = said_of(host);
    let no_environment = "main has no .koyo/ environment. An agent can set one up.";
    assert_eq!(
        said.branches,
        [
            Base {
                branch: local("main"),
                no_environment: Some(no_environment.into()),
            },
            Base {
                branch: local("koyo/environment"),
                no_environment: None,
            },
        ]
    );
    let offered = Offered {
        branch: local("koyo/environment"),
        said: "koyo/environment has one.".into(),
    };
    assert_eq!(said.environment, Some(offered));
    assert_eq!((said.prefix.as_deref(), said.folder), (Some("me"), "/work/koyo".into()));
}

#[test]
fn a_server_says_why_it_cant_take_a_worktree_as_its_facts_do() {
    let naming = Naming {
        branch: String::new(),
        from: Named::as_is("mini"),
        to: Named::as_is("buildbox"),
        to_device: None,
    };
    let facts = |git: Option<&str>, readiness: Readiness| Facts {
        home: "/home/me".into(),
        shell: "/bin/bash".into(),
        data_dir: "/data".into(),
        worktrees_dir: "/work".into(),
        worktrees_dir_chosen: false,
        waits_for_login: false,
        git: git.map(str::to_owned),
        system: System::Linux,
        cloud: Cloud {
            incus: None,
            pool: None,
            readiness,
        },
    };
    let no_incus = Readiness::NotReady {
        reason: Unready::NoIncus,
        done: Vec::new(),
        failed: None,
    };
    assert_eq!(why_of(None, &naming).as_deref(), Some("Offline"));
    let without_git = facts(None, Readiness::Ready);
    let said = why_of(Some(&without_git), &naming);
    assert_eq!(said.as_deref(), Some("git isn't installed on buildbox."));
    let unready = facts(Some("2.47.3"), no_incus);
    let said = format!("Not ready for Cloud: {}", Unready::NoIncus.why());
    assert_eq!(why_of(Some(&unready), &naming), Some(said));
    assert_eq!(why_of(Some(&facts(Some("2.47.3"), Readiness::Ready)), &naming), None);
}

#[test]
fn every_file_offered_is_ticked_at_first_but_those_with_prod_in_their_name() {
    let offered = |path: &str| Offering {
        path: path.into(),
        size: 12,
    };
    let files = workspace::Offered {
        files: vec![offered(".env"), offered(".env.production")],
    };
    let ticks: Vec<(String, bool)> = (ticked(files).into_iter())
        .map(|file| (file.path, file.ticked))
        .collect();
    assert_eq!(ticks, [(".env".to_owned(), true), (".env.production".to_owned(), false)]);
}
