use std::path::{Path, PathBuf};

use koyo_workspace_control::{ClientError, Code, Facts};

use crate::{Host, SHELL};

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
    };
    assert_eq!(host.client.facts().unwrap(), default);

    let folder = host.root.join("elsewhere");
    host.client.set_worktrees_dir(Some(&folder)).unwrap();
    let chosen = host.client.facts().unwrap();
    assert_eq!((chosen.worktrees_dir, chosen.worktrees_dir_chosen), (folder.clone(), true));
    host.restart();
    assert_eq!(host.client.facts().unwrap().worktrees_dir, folder);

    let relative = host.client.set_worktrees_dir(Some(Path::new("work")));
    assert!(matches!(relative, Err(ClientError::Failed(failure)) if failure.code == Code::Invalid));
    assert_eq!(host.client.facts().unwrap().worktrees_dir, folder);
    host.client.set_worktrees_dir(None).unwrap();
    assert_eq!(host.client.facts().unwrap(), default);
}
