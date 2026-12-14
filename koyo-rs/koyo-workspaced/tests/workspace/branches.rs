use koyo_workspace_control::{Prefix, Ref};

use crate::{Host, git, origin};

fn custom(prefix: &str) -> Prefix {
    Prefix::Custom {
        prefix: prefix.into(),
    }
}

#[test]
fn branches_say_the_default_base_and_the_prefix_each_kind_gives() {
    let host = Host::new();
    let app = host.clone("app");
    git(&app, &["config", "github.user", "me"]);
    host.client().add_project(&app).unwrap();

    let bases = host.client().branches(&app, Prefix::GithubUser).unwrap();
    assert_eq!(bases.default, Some(origin("main")));
    assert_eq!(bases.prefix.as_deref(), Some("me"));
    for branch in [
        Ref::Local {
            branch: "main".into(),
        },
        origin("main"),
        origin("shared"),
    ] {
        assert!(bases.branches.contains(&branch), "{branch:?} missing");
    }
    assert!(
        !bases
            .branches
            .iter()
            .any(|branch| *branch == origin("HEAD"))
    );

    let prefix = |prefix| host.client().branches(&app, prefix).unwrap().prefix;
    assert_eq!(prefix(custom(" team ")).as_deref(), Some("team"));
    assert_eq!(prefix(custom("  ")), None);
    assert_eq!(prefix(Prefix::None), None);

    let plain = host.repo("plain");
    host.client().add_project(&plain).unwrap();
    let bases = host.client().branches(&plain, Prefix::GithubUser).unwrap();
    assert_eq!(bases.prefix, None, "no GitHub user is known there");
    assert_eq!(
        bases.default,
        Some(Ref::Local {
            branch: "main".into()
        })
    );
}
