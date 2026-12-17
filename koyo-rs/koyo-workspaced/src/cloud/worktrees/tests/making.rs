//! A worktree's container made step by step (`docs/cloud.md` 3.5, 6.1, claims 5 and 7), nothing
//! run in it until its system says it runs (3.3), its row saying the environment's making only
//! while it's made, nothing counted of what Nix fetches as it makes the project's environment
//! there and what Compose counts as it pulls the services' images, and
//! for a second making how long its steps take as the first's took, its commits as git commits on the Mac it's made from, a second of the same
//! `.koyo/` from the same environment, the steps its `.koyo/koyo.yml` names alone taken, timed and
//! reckoned in what's left, and **Try Again** after a step failed, the project's `install` said
//! as what failed in the environment's making as in the container's own.

use koyo_incus::StateChange;
use koyo_incus::testing::Exec;

use super::*;
use crate::store::Timed;

#[test]
fn a_worktree_s_container_is_made_step_by_step_with_the_ticked_files_alone() {
    let server = Server::new("cloud-making");
    let name = "monorepo-fix-login";
    let tree = git(&server.mac, &["rev-parse", "HEAD:.koyo"]);
    let environment = snapshot::name("monorepo", tree.trim());
    server.gate(&environment, "install");
    for step in ["develop", "install", "services", "start"] {
        server.gate(name, step);
    }

    let (project, made) = server.create_from_mac("Fix Login", from_main(), &[".env"]).unwrap();
    assert_eq!(made.path, server.checkout(name));
    assert_eq!(made.head, Head::Branch("fix-login".into()));
    assert!(working(ContainerStep::Environment)(&made), "{:?}", made.container);
    server.until(&project, &made, working(ContainerStep::Environment));
    server.release(&environment, "install");
    server.until(&project, &made, working(ContainerStep::Container));
    server.release(name, "develop");
    server.until(&project, &made, working(ContainerStep::Install));
    server.release(name, "install");
    server.until(&project, &made, counted(ContainerStep::Services, PULLED));
    server.release(name, "services");
    server.until(&project, &made, working(ContainerStep::Start));
    server.release(name, "start");
    let listed = server.until(&project, &made, running);
    assert_eq!(listed.head, Head::Branch("fix-login".into()));

    let checkout = server.checkout(name);
    assert_eq!(git(&checkout, &["branch", "--show-current"]).trim(), "fix-login");
    assert_eq!(fs::read_to_string(checkout.join("installed")).unwrap(), "1\n");
    assert_eq!(fs::read_to_string(checkout.join("started")).unwrap(), "services\nstarted\n");
    assert_eq!(fs::read_to_string(checkout.join(".env")).unwrap(), format!("{SECRET}\n"));
    assert!(!checkout.join(".env.production").exists());
    let shared = git(&project, &["cat-file", "--batch-all-objects", "--batch"]);
    assert!(!shared.contains(SECRET) && !shared.contains(PRODUCTION));
    let own = server.root.join("workspace/makings");
    assert_eq!(fs::read_dir(own).map_or(0, Iterator::count), 0);
    let repository = server.layout.repository();
    let config = format!("{repository}/config");
    assert_eq!(git(&server.root, &["config", "--file", &config, "user.email"]).trim(), "ada@example.com");
    assert!(git(Path::new(&repository), &["for-each-ref", "refs/koyo/bases"]).is_empty());
    assert!(git(&project, &["for-each-ref", "refs/koyo"]).is_empty());

    assert_container(&server, name, &environment, &project, &made.id.0);

    let home = Path::new(&server.layout.home);
    let profile = fs::read_to_string(home.join(".koyo/profile")).unwrap();
    let config = format!("export CLAUDE_CONFIG_DIR='{}/.claude'", server.layout.home);
    assert!(profile.contains(&config), "{profile}");
    let programs = server.data.join("harnesses/.local/bin");
    assert!(profile.contains(&format!("export PATH='{}", programs.display())), "{profile}");
    let environment_sh = fs::read_to_string(home.join(".koyo/environment.sh")).unwrap();
    assert_eq!(environment_sh, "export FROM_FLAKE=1\n");
    assert!(home.join(".koyo/terminal/resources/shell-integration").is_dir());
    assert!(fs::read_dir(home.join(".koyo/terminal/terminfo")).unwrap().count() > 0);

    assert_execs(&server, name, &environment);
}

#[test]
fn a_container_commits_as_git_commits_on_the_mac_where_no_user_name_is_set() {
    let server = Server::new("cloud-identity");
    git(&server.mac, &["config", "--unset", "user.name"]);
    git(&server.mac, &["config", "author.name", "Ada Lovelace"]);
    let (project, made) = server.create_from_mac("Fix Login", from_main(), &[]).unwrap();
    server.until(&project, &made, running);

    let checkout = server.checkout("monorepo-fix-login");
    let committed = Command::new("git")
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
        .args(["commit", "--allow-empty", "--quiet", "-m", "Mine"])
        .current_dir(&checkout)
        .output()
        .unwrap();
    assert!(committed.status.success(), "{}", String::from_utf8_lossy(&committed.stderr));
    let said = git(&checkout, &["log", "-1", "--format=%an <%ae>%n%cn <%ce>"]);
    assert_eq!(said, "Ada Lovelace <ada@example.com>\nAda Lovelace <ada@example.com>\n");
}

/// The worktree `name`'s container as the making left it, copied from `environment`'s snapshot
/// and sharing `project`'s repository, and the environment's own container stopped.
fn assert_container(server: &Server, name: &str, environment: &str, project: &Path, worktree: &str) {
    let instances = server.model.instances(WORKTREES);
    let container = &instances[name];
    assert_eq!(
        container.source,
        json!({"type": "copy", "source": format!("{environment}/ready"),
            "project": ENVIRONMENTS})
    );
    assert_eq!(container.config["boot.autostart"], "true");
    assert_eq!(container.config["user.koyo.project"], format!("minted:{PROJECT_ID}"));
    assert_eq!(container.config["user.koyo.worktree"], worktree);
    assert!(!container.config.contains_key("user.koyo.used"), "{:?}", container.config);
    assert_eq!(
        container.config.get("user.koyo.started"),
        container.last_used_at.as_ref()
    );
    let devices: Vec<&str> = container.devices.keys().map(String::as_str).collect();
    assert_eq!(devices, [
        "koyo-door",
        "koyo-editor",
        "koyo-editor-link",
        "koyo-harness-local-bin",
        "koyo-harness-local-share-claude",
        "koyo-harness-opencode-bin",
        "koyo-install",
        "koyo-repository",
    ]);
    let repository_share = &container.devices["koyo-repository"];
    assert_eq!(repository_share["source"], project.to_str().unwrap());
    assert_eq!(repository_share["readonly"], "true");
    let door = &container.devices["koyo-door"];
    let inside = server.data.join("gateway").join("door.sock");
    assert_eq!(door["listen"], format!("unix:{}", inside.display()));
    let socket = server.root.join("gateway").join("doors").join(format!("{name}.sock"));
    assert_eq!(door["connect"], format!("unix:{}", socket.display()));
    assert_eq!(server.gateway.doors()[0], format!("open {name}"), "its door opened as it's made");
    let editor = server.data.join("editor").join(worktree);
    let inside = format!("{}/.koyo/editor", server.layout.home);
    let reached = &container.devices["koyo-editor"];
    assert_eq!(
        [&reached["bind"], &reached["listen"], &reached["connect"], &reached["mode"]],
        ["host", &format!("unix:{}", editor.join("server.sock").display()), &format!("unix:{inside}/server.sock"), "0600"]
    );
    let link = &container.devices["koyo-editor-link"];
    assert_eq!(
        [&link["bind"], &link["listen"], &link["connect"], &link["uid"], &link["mode"]],
        ["container", &format!("unix:{inside}/link.sock"), &format!("unix:{}", editor.join("link.sock").display()), "1000", "0600"]
    );
    assert!(editor.is_dir(), "the Editor's folder here is made with the container");
    assert_eq!(server.root.join("install").display().to_string(), container.devices["koyo-install"]["source"]);
    let environments = server.model.instances(ENVIRONMENTS);
    let made_from = &environments[environment];
    assert_eq!(made_from.status, "Stopped");
    assert_eq!(made_from.config["boot.autostart"], "false");
    assert!(made_from.config.contains_key("user.koyo.used"));
    assert_eq!(made_from.snapshots.len(), 1);
}

/// Every exec the making ran: each container's first the wait for it to be up, as root only
/// those waits, the rest as koyo, and no secret on a command line.
fn assert_execs(server: &Server, name: &str, environment: &str) {
    let execs = server.standin.execs();
    for instance in [environment, name] {
        let first = execs.iter().find(|exec| exec.instance == instance).unwrap();
        assert!(waits_for_up(&first.argv), "{instance} ran {first:?} before it was up");
    }
    let (as_root, as_koyo): (Vec<_>, Vec<_>) = execs.iter().partition(|exec| exec.user == 0);
    let (waits, made): (Vec<&Exec>, Vec<&Exec>) =
        as_root.iter().copied().partition(|exec| waits_for_up(&exec.argv));
    assert!(made.is_empty(), "{made:?}");
    for exec in waits {
        assert!([name, environment].contains(&exec.instance.as_str()), "{exec:?}");
    }
    for exec in as_koyo {
        assert_eq!((exec.user, exec.group), (1000, 1000), "{exec:?}");
        assert!([name, environment].contains(&exec.instance.as_str()), "{exec:?}");
    }
    server.standin.assert_nothing_on_a_command_line(&[SECRET, PRODUCTION]);
}

#[test]
fn nothing_runs_in_a_worktree_s_container_until_its_system_says_it_runs() {
    let server = Server::new("cloud-making-ready");
    let name = "monorepo-fix-login";
    server.model.hold_ready(WORKTREES, name);
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    server.standin.wait_for(&format!("instance-started of {WORKTREES}/{name}"));
    server.standin.client().change_state(name, StateChange::ForceStop).unwrap();
    let failed = server.until(&project, &made, |worktree| {
        matches!(worktree.container, Some(ContainerState::Failed { .. }))
    });
    let why = "The container stopped before its system said it was up.";
    assert_eq!(failed.container, Some(failed_in_koyo(ContainerStep::Container, why)));
    let ran: Vec<Exec> = (server.standin.execs().into_iter())
        .filter(|exec| exec.instance == name)
        .collect();
    assert!(ran.is_empty(), "{name} ran {ran:?} before its system said it runs");
}

/// Which worktree a container holds is what the server keeps of it, never what the container's
/// own code writes: a record in it that names another worktree's id lists it as its own still.
#[test]
fn a_container_s_record_says_nothing_of_which_worktree_it_holds() {
    let server = Server::new("cloud-record-id");
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    server.until(&project, &made, running);
    let repository = server.layout.repository();
    let record = Path::new(&repository).join("worktrees/monorepo-fix-login/koyo-worktree.json");
    let kept = fs::read_to_string(&record).unwrap();
    assert!(kept.contains(&made.id.0), "{kept}");
    fs::write(&record, kept.replace(&made.id.0, "w-another")).unwrap();
    let listed = server.client.worktrees(&project).unwrap().worktrees;
    let ids: Vec<&str> = listed.iter().map(|worktree| worktree.id.0.as_str()).collect();
    assert_eq!(ids, [made.id.0.as_str()]);
}

#[test]
fn a_second_worktree_of_the_same_koyo_reuses_its_environment_and_not_its_branch() {
    let server = Server::new("cloud-again");
    git(&server.mac, &["branch", "fix-login"]);
    let (project, first) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    server.until(&project, &first, running);
    let copies = |server: &Server| {
        let changes = server.standin.changes().into_iter();
        changes
            .filter(|request| request.method == "POST")
            .filter(|request| request.target == format!("/1.0/instances?project={ENVIRONMENTS}"))
            .count()
    };
    assert_eq!(copies(&server), 1);

    let taken = format!("{SERVER} has fix-login in another worktree.");
    let existing = Start::Existing {
        branch: Ref::Local {
            branch: "fix-login".into(),
        },
    };
    let refused = server.create_from_mac("", existing, &[]).unwrap_err();
    assert_eq!((refused.code, refused.message), (Code::Refused, taken.clone()));
    let refused = server.create_from_mac("fix-login", from_main(), &[]).unwrap_err();
    assert_eq!(refused.message, taken);
    let tip = git(&server.mac, &["rev-parse", "main"]);
    git(&project, &["update-ref", "refs/heads/main", tip.trim()]);
    git(&project, &["update-ref", "refs/heads/taken", tip.trim()]);
    let refused = server.client.create_worktree(&project, "taken", from_main()).unwrap_err();
    assert_eq!(refused.to_string(), "A branch named “taken” already exists.");

    let tree = git(&server.mac, &["rev-parse", "main:.koyo"]);
    let name = snapshot::name("monorepo", tree.trim());
    let environment = server.service.cloud.environments.lock(&name);
    let looking = environment.lock();
    let second = server.client.create_worktree(&project, "docs", from_main()).unwrap();
    assert_eq!(second.path, server.checkout("monorepo-docs"));
    assert!(working(ContainerStep::Container)(&second), "{:?}", second.container);
    let Some(ContainerState::Working { pace, .. }) = second.container else {
        panic!("{:?}", second.container);
    };
    assert!(
        pace.takes.is_some() && pace.after.is_some(),
        "as the first making took: {pace:?}"
    );
    server.until(&project, &second, working(ContainerStep::Container));
    drop(looking);
    server.until(&project, &second, running);
    assert_eq!(copies(&server), 1);
    let listed = server.client.worktrees(&project).unwrap().worktrees;
    let mut heads: Vec<&Head> = listed.iter().map(|worktree| &worktree.head).collect();
    heads.sort_by_key(|head| format!("{head:?}"));
    assert_eq!(heads, [&Head::Branch("docs".into()), &Head::Branch("fix-login".into())]);
}

/// Building the environment counts nothing of what Nix fetches, so its row shows no bar: Nix
/// says how much there is only as it finds out, a realisation at a time, and a count of it went
/// from full back to empty (cycle 10, D-34).
#[test]
fn the_environment_s_making_counts_nothing_of_what_nix_fetches() {
    let server = Server::new("cloud-making-uncounted");
    let tree = git(&server.mac, &["rev-parse", "HEAD:.koyo"]);
    let environment = snapshot::name("monorepo", tree.trim());
    server.gate(&environment, "develop");

    let (project, made) = server.create_from_mac("Fix Login", from_main(), &[]).unwrap();
    let at_work = server.hold(&format!("{environment}-develop"));
    let building = server.until(&project, &made, working(ContainerStep::Environment));
    let Some(ContainerState::Working { pace, .. }) = building.container else {
        panic!("{:?}", building.container);
    };
    assert_eq!(pace.count, None, "Nix has said it's to copy 4 paths and copied 1");
    drop(at_work);
    server.until(&project, &made, running);
}

#[test]
fn a_making_takes_and_times_only_the_steps_its_koyo_yml_names() {
    let server = Server::new("cloud-making-planned");
    fs::write(server.mac.join(".koyo/koyo.yml"), "").unwrap();
    git(&server.mac, &["commit", "--quiet", "--all", "-m", "nothing to install or start"]);
    let name = "monorepo-fix-login";
    server.gate(name, "develop");

    let (project, made) = server.create_from_mac("Fix Login", from_main(), &[]).unwrap();
    let developing = server.until(&project, &made, working(ContainerStep::Container));
    let Some(ContainerState::Working { pace, .. }) = developing.container else {
        panic!("{:?}", developing.container);
    };
    assert_eq!(pace.after, Some(0), "no step is planned after the container's");
    server.release(name, "develop");
    server.until(&project, &made, running);

    let store = server.service.store.lock();
    assert!(store.takes(&project, Timed::Container).is_some());
    for step in [Timed::Install, Timed::Services, Timed::Start] {
        assert_eq!(store.takes(&project, step), None, "{step:?} isn't one of its steps");
    }
}

#[test]
fn try_again_after_install_failed_takes_the_making_from_install_without_a_second_copy() {
    let server = Server::new("cloud-try-again");
    let name = "monorepo-fix-login";
    let fail = server.root.join(format!("fail-install-{name}"));
    fs::write(&fail, "").unwrap();
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[".env"]).unwrap();
    let failed = server.until(&project, &made, |worktree| {
        matches!(worktree.container, Some(ContainerState::Failed { .. }))
    });
    let install = failed_by(ContainerStep::Install, ProjectPart::Install, "install exited with 1");
    assert_eq!(failed.container, Some(install));
    fs::remove_file(&fail).unwrap();
    server.client.try_container_again(&project, &made.id).unwrap();
    server.until(&project, &made, running);
    let copies = (server.standin.changes().into_iter())
        .filter(|request| request.method == "POST")
        .filter(|request| request.target == format!("/1.0/instances?project={WORKTREES}"))
        .count();
    assert_eq!(copies, 1);
    let checkout = server.checkout(name);
    assert_eq!(fs::read_to_string(checkout.join(".env")).unwrap(), format!("{SECRET}\n"));
    assert_eq!(fs::read_to_string(checkout.join("installed")).unwrap(), "1\n");
    let again = server.client.try_container_again(&project, &made.id).unwrap_err();
    assert_eq!(again.to_string(), format!("No container of {} is being made.", made.id));
}

#[test]
fn an_install_that_fails_as_the_environment_is_made_fails_the_making_as_install_s() {
    let server = Server::new("cloud-making-environment-install");
    let tree = git(&server.mac, &["rev-parse", "HEAD:.koyo"]);
    let environment = snapshot::name("monorepo", tree.trim());
    fs::write(server.root.join(format!("fail-install-{environment}")), "").unwrap();
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    let failed = server.until(&project, &made, |worktree| {
        matches!(worktree.container, Some(ContainerState::Failed { .. }))
    });
    let install = "install exited with 1";
    let at_environment = failed_by(ContainerStep::Environment, ProjectPart::Install, install);
    assert_eq!(failed.container, Some(at_environment));
    let sentence = failed.container.unwrap().sentence();
    assert_eq!(sentence.as_deref(), Some("Couldn't install dependencies"));
    assert!(!server.model.instances(ENVIRONMENTS).contains_key(&environment));
}

#[test]
fn a_worktree_in_a_container_has_no_checkout_among_the_host_s_own_files_to_follow() {
    let server = Server::new("cloud-no-checkout");
    let (project, made) = server.create_from_mac("Fix Login", from_main(), &[]).unwrap();
    let (states, _following) = server.client.follow_checkout(&project, &made.id).unwrap();
    assert_eq!(states.recv_timeout(WAIT), Ok(None));
}
