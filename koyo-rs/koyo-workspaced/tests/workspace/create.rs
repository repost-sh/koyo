//! A new worktree: on a Mac host, a folder in the host's worktrees folder; on a server, a
//! container of its own, which it refuses to make until Cloud on it is ready (the making itself
//! is the service's own tests', against a stand-in Incus, `cloud::worktrees`).

#[cfg(not(target_os = "linux"))]
mod folders {
    use koyo_workspace_control::{Head, Prefix, Ref, Start};

    use crate::{Host, git, origin, until};

    #[test]
    fn a_worktree_is_made_in_the_hosts_folder_on_a_new_branch_or_an_existing_one() {
        let host = Host::new();
        let app = host.clone("app");
        host.client().add_project(&app).unwrap();
        let folder = host.root.join("worktrees");
        host.client().set_worktrees_dir(Some(&folder)).unwrap();
        let (notices, _following) = host.client().follow_worktrees(&app).unwrap();

        let fresh = host
            .client()
            .create_worktree(
                &app,
                "Fix Retries",
                Start::NewBranch {
                    base: origin("main"),
                    prefix: Some("me".into()),
                },
            )
            .unwrap();
        assert_eq!(fresh.path, folder.join("app").join("fix-retries"));
        assert_eq!(fresh.head, Head::Branch("me/fix-retries".into()));
        assert!(!fresh.main);
        until(&notices, |followed| followed.worktrees.contains(&fresh));

        git(&app, &["branch", "feature", "main"]);
        let local = Start::Existing {
            branch: Ref::Local {
                branch: "feature".into(),
            },
        };
        let existing = host.client().create_worktree(&app, "", local).unwrap();
        assert_eq!(existing.path, folder.join("app").join("feature"));
        assert_eq!(existing.head, Head::Branch("feature".into()));

        let remote = Start::Existing {
            branch: origin("shared"),
        };
        let tracking = host.client().create_worktree(&app, "", remote).unwrap();
        assert_eq!(tracking.path, folder.join("app").join("shared"));
        assert_eq!(tracking.head, Head::Branch("shared".into()));
        until(&notices, |followed| followed.worktrees.len() == 4);
    }

    #[test]
    fn without_a_folder_set_new_worktrees_go_in_the_hosts_default() {
        let host = Host::new();
        let app = host.repo("app");
        host.client().add_project(&app).unwrap();
        let start = Start::NewBranch {
            base: Ref::Local {
                branch: "main".into(),
            },
            prefix: None,
        };
        let made = host.client().create_worktree(&app, "work", start).unwrap();
        let default = host.root.join("home").join("koyo").join("workspaces");
        assert_eq!(made.path, default.join("app").join("work"));
        assert_eq!(made.head, Head::Branch("work".into()));
    }

    #[test]
    fn new_worktrees_go_in_a_folder_named_after_the_project_not_after_its_repositorys_folder() {
        let host = Host::new();
        host.clone("app");
        let bare = host.root.join("app.git");
        let site = host.repo("site-checkout");
        git(
            &site,
            &[
                "remote",
                "add",
                "origin",
                "https://example.com/Team/Site.git",
            ],
        );
        let folder = host.root.join("worktrees");
        host.client().set_worktrees_dir(Some(&folder)).unwrap();
        let main = || Start::NewBranch {
            base: Ref::Local {
                branch: "main".into(),
            },
            prefix: None,
        };
        for project in [&bare, &site] {
            host.client().add_project(project).unwrap();
        }
        let made = host.client().create_worktree(&bare, "one", main()).unwrap();
        assert_eq!(
            made.path,
            folder.join("app").join("one"),
            "less the bare repository's .git"
        );
        let made = host.client().create_worktree(&site, "two", main()).unwrap();
        assert_eq!(
            made.path,
            folder.join("site").join("two"),
            "after its remote"
        );
        for (project, made) in [(&bare, "app"), (&site, "site")] {
            let bases = host.client().branches(project, Prefix::None).unwrap();
            assert_eq!(bases.folder, folder.join(made), "where its branches say");
        }
    }
}

#[cfg(target_os = "linux")]
mod server {
    use koyo_workspace_control::{ClientError, Code, Ref, Start};

    use crate::Host;
    use crate::cloud::settled;

    #[test]
    fn a_new_worktree_on_a_server_is_refused_until_cloud_is_ready_saying_why() {
        let host = Host::new();
        let app = host.repo("app");
        host.client().add_project(&app).unwrap();
        settled(&host);
        let start = Start::NewBranch {
            base: Ref::Local {
                branch: "main".into(),
            },
            prefix: None,
        };
        let made = host.client().create_worktree(&app, "fix", start);
        let Err(ClientError::Failed(failure)) = made else {
            panic!("made {made:?}");
        };
        assert_eq!(failure.code, Code::Refused);
        assert!(failure.message.contains("Incus doesn't answer on "), "{}", failure.message);
        assert_eq!(host.client().worktrees(&app).unwrap().worktrees.len(), 1);
    }
}
