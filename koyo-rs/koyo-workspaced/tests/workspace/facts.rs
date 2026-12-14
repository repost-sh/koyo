use std::path::{Path, PathBuf};

use koyo_workspace_control::{
    Checked, ClientError, Code, Facts, Key, Reason, Ref, Start, WorktreeId,
};

use crate::cloud::settled;
use crate::{Host, SHELL, git};

/// The version of the git the tests run, as `git --version` says it after `git version `.
fn version(host: &Host) -> String {
    let said = git(&host.root, &["--version"]);
    let version = said.trim().strip_prefix("git version ").unwrap();
    version.to_owned()
}

/// The git the tests run, where it's installed.
fn installed_git() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap();
    (std::env::split_paths(&path))
        .map(|folder| folder.join("git"))
        .find(|git| git.is_file())
        .unwrap()
}

#[test]
fn the_facts_are_the_hosts_and_its_worktrees_folder_is_its_own_setting() {
    let host = Host::new();
    let home = host.root.join("home");
    let default = Facts {
        home: home.clone(),
        shell: PathBuf::from(SHELL),
        data_dir: host.root.join("data"),
        worktrees_dir: home.join("koyo").join("workspaces"),
        worktrees_dir_chosen: false,
        waits_for_login: false,
        git: Some(version(&host)),
        system: koyo_gateway_control::System::THIS,
        cloud: settled(&host),
    };
    assert_eq!(host.client().facts().unwrap(), default);

    let folder = host.root.join("elsewhere");
    host.client().set_worktrees_dir(Some(&folder)).unwrap();
    let chosen = host.client().facts().unwrap();
    assert_eq!((chosen.worktrees_dir, chosen.worktrees_dir_chosen), (folder.clone(), true));
    host.restart();
    assert_eq!(host.client().facts().unwrap().worktrees_dir, folder);

    let relative = host.client().set_worktrees_dir(Some(Path::new("work")));
    assert!(matches!(relative, Err(ClientError::Failed(failure)) if failure.code == Code::Invalid));
    assert_eq!(host.client().facts().unwrap().worktrees_dir, folder);
    host.client().set_worktrees_dir(None).unwrap();
    settled(&host);
    assert_eq!(host.client().facts().unwrap(), default);
}

#[test]
fn a_host_without_git_says_so_and_takes_no_work_until_git_is_installed_while_it_runs() {
    let host = Host::without_git();
    let app = host.repo("app");
    let key = Key::Minted { id: "app".into() };
    let worktree = WorktreeId("from-elsewhere".into());
    assert_eq!(host.client().facts().unwrap().git, None);
    let start = Start::NewBranch {
        base: Ref::Local {
            branch: "main".into(),
        },
        prefix: None,
    };
    let made = host.client().create_worktree(&app, "fix", start);
    assert!(
        matches!(&made, Err(ClientError::Failed(failure))
            if failure.code == Code::Refused
                && failure.message == "git isn't installed on this host."),
        "{made:?}"
    );
    assert_eq!(
        host.client().check_move(&key, &worktree, "main", false).unwrap(),
        Checked::Refused {
            reason: Reason::NoGit
        }
    );

    std::os::unix::fs::symlink(installed_git(), host.root.join("bin").join("git")).unwrap();
    assert_eq!(host.client().facts().unwrap().git, Some(version(&host)));
    #[cfg(not(target_os = "linux"))]
    assert_eq!(
        host.client().check_move(&key, &worktree, "main", false).unwrap(),
        Checked::First { tip: None }
    );
}
