//! **Save** (`docs/cloud.md` 4.2 step 5), which makes the environment from scratch, tries it in a
//! container of its own and saves it on `koyo/environment` in the container's repository and the
//! server's, its commit by whom the save says, which a second service, as this Mac's, takes,
//! saying the steps it took as it goes, since when the one under way began, nothing counted of
//! what Nix fetches, and noting how long each took, its first step the environment's making when
//! the server has none; or says which step failed, after which steps: the
//! project's, Nix, `install`, its services or `start`, with its output, committing nothing, the
//! project's `install` said as that in the environment's making as in the trial, or
//! Koyo's own work, why, in a line; and a save of an environment the server has says only its
//! trial, from the first; services that don't come up in the trial fail their own step, saying
//! so, before `start` runs.

use koyo_workspace_control::{Identity, Pace, SaveFailure, Signature};

use super::*;
use crate::store::{Store, Timed};

/// Whether `save` is under way at `step`, after the steps `done`.
fn at(save: &Save, done: &[SaveStep], step: SaveStep) -> bool {
    matches!(save, Save::Saving { done: took, step: now, .. } if took == done && *now == step)
}

/// Whom git commits as in the project's checkout on the Mac that saves, who a save's commit is
/// by: not whom the container's repository commits as, Ada.
fn by() -> Signature {
    let identity = |email: &str| Identity {
        name: "Ana Lima".into(),
        email: email.into(),
    };
    Signature {
        author: identity("ana@example.com"),
        committer: identity("ana@work.example"),
    }
}

#[test]
fn save_commits_koyo_alone_keeps_its_branch_on_the_server_and_this_mac_takes_it() {
    let mut server = Server::new("cloud-save");
    let mac = mac_service(&server);
    let (project, made) = set_up(&server);
    let checkout = server.checkout(NAME);
    let base = git(&checkout, &["rev-parse", "HEAD"]).trim().to_owned();
    write_koyo(&server, &checkout);
    fs::write(checkout.join("README.md"), "monorepo, changed\n").unwrap();
    fs::write(checkout.join("notes.md"), "staged\n").unwrap();
    git(&checkout, &["add", "notes.md"]);
    server.client.follow_environment(&project, &made.id).unwrap();
    let tree = written_tree(&server);
    let environment = snapshot::name("monorepo", &tree);
    server.gate(&environment, "develop");
    server.gate(&environment, "install");
    let trial = format!("{environment}-trial");
    server.gate(&trial, "start");

    let asked = Arc::new(Mutex::new(Vec::new()));
    let before = Pace::now();
    server.service.save(&project, &made.id, by(), taken_by(&mac, &project, &asked)).unwrap();
    let first = server.service.saving_now(&made.id).unwrap();
    assert!(at(&first, &[], SaveStep::Environment), "its first step: {first:?}");
    let at_work = server.hold(&format!("{environment}-develop"));
    let building = environment_until(&server, |now| matches!(now.save, Save::Saving { .. }));
    assert!(at(&building.save, &[], SaveStep::Environment), "said first: {:?}", building.save);
    let Save::Saving { done, pace, .. } = building.save else {
        panic!("{:?}", building.save);
    };
    assert!(done.is_empty());
    assert_eq!(pace.count, None, "Nix has said it's to copy 4 paths and copied 1");
    assert!(pace.since >= before && pace.since <= Pace::now(), "{pace:?}");
    assert!(pace.takes.is_some(), "as the setup's making built the empty environment");
    assert_eq!(pace.after, None, "no save tried an environment before");
    let again = server.service.save(&project, &made.id, by(), taken_by(&mac, &project, &asked));
    assert_eq!(again.unwrap_err().message, "Its environment is being saved.");
    drop(at_work);
    server.pass(&format!("{environment}-install"));
    let took = [
        SaveStep::Environment,
        SaveStep::Container,
        SaveStep::Install,
        SaveStep::Services,
    ];
    environment_until(&server, |environment| at(&environment.save, &took, SaveStep::Start));
    server.pass(&format!("{trial}-start"));
    let saved = environment_until(&server, |environment| environment.save == Save::Saved);
    assert_eq!(saved.written.tree.unwrap(), tree);
    let store = Store::load(&server.dir).unwrap();
    let timed = [
        Timed::Environment,
        Timed::Trial,
        Timed::Install,
        Timed::Services,
        Timed::Start,
        Timed::Branch,
    ];
    for step in timed {
        assert!(store.takes(&project, step).is_some(), "how long {step:?} took is noted");
    }

    let repository = PathBuf::from(server.layout.repository());
    let branch = format!("refs/heads/{ENVIRONMENT_BRANCH}");
    let commit = tip(&repository, &branch).unwrap();
    let said = git(&repository, &["log", "-1", "--format=%an <%ae>%n%cn <%ce>%n%s%n%P", &commit]);
    let by = "Ana Lima <ana@example.com>\nAna Lima <ana@work.example>";
    assert_eq!(said, format!("{by}\nAdd Koyo environment\n{base}\n"));
    let changed = git(&repository, &["diff", "--name-only", &base, &commit]);
    assert_eq!(changed, ".koyo/flake.lock\n.koyo/flake.nix\n.koyo/koyo.yml\n");
    assert_eq!(git(&checkout, &["rev-parse", "HEAD"]).trim(), commit);
    assert_eq!(status(&checkout), " M README.md\nA  notes.md\n");
    assert_eq!(tip(&project, &branch), Some(commit.clone()));
    assert_eq!(tip(&server.mac, &branch), Some(commit));
    assert_eq!(*asked.lock(), [ENVIRONMENT_BRANCH]);
    for refs in [&repository, &project, &server.mac] {
        assert_eq!(git(refs, &["for-each-ref", "refs/koyo/bases"]), "", "{}", refs.display());
    }

    let environments = server.model.instances(ENVIRONMENTS);
    assert_eq!(environments[&environment].snapshots.len(), 1);
    assert!(!environments.contains_key(&format!("{environment}-trial")));
    let trial = server.checkout(&format!("{environment}-trial"));
    assert_eq!(fs::read_to_string(trial.join("installed")).unwrap(), "1\n");
    assert_eq!(fs::read_to_string(trial.join("started")).unwrap(), "services\nstarted\n");
    let container = &server.model.instances(WORKTREES)[NAME];
    assert_eq!(container.config.get("user.koyo.saved"), Some(&tree));

    server.service.stop();
    server.start_again();
    server.until(&project, &made, running);
    server.client.follow_environment(&project, &made.id).unwrap();
    environment_until(&server, |environment| environment.save == Save::Saved);
}

#[test]
fn an_install_that_fails_in_the_trial_says_so_with_its_output_and_commits_nothing() {
    let server = Server::new("cloud-save-failed");
    let (project, made) = set_up(&server);
    let checkout = server.checkout(NAME);
    let base = git(&checkout, &["rev-parse", "HEAD"]).trim().to_owned();
    write_koyo(&server, &checkout);
    let before = status(&checkout);
    server.client.follow_environment(&project, &made.id).unwrap();
    let tree = written_tree(&server);
    let trial = format!("{}-trial", snapshot::name("monorepo", &tree));
    fs::write(server.root.join(format!("fail-install-{trial}")), "").unwrap();

    let asked = Arc::new(Mutex::new(Vec::new()));
    let asking = Arc::clone(&asked);
    let never: Taker = Box::new(move |_, branch| {
        asking.lock().push(branch.to_owned());
        Ok(())
    });
    server.service.save(&project, &made.id, by(), never).unwrap();
    let failed = environment_until(&server, |environment| {
        matches!(environment.save, Save::Failed { .. })
    });
    let said = Save::Failed {
        done: vec![SaveStep::Environment, SaveStep::Container],
        step: SaveStep::Install,
        failure: SaveFailure::Project {
            part: ProjectPart::Install,
            detail: "install exited with 1".to_owned(),
            output: format!("installing {trial}"),
        },
    };
    assert_eq!(failed.save, said);

    let repository = PathBuf::from(server.layout.repository());
    let branch = format!("refs/heads/{ENVIRONMENT_BRANCH}");
    assert_eq!(tip(&repository, &branch), Some(base.clone()));
    assert_eq!(git(&checkout, &["rev-parse", "HEAD"]).trim(), base);
    assert_eq!(status(&checkout), before);
    let committed = |refs: &Path, which: &str| git(refs, &["log", which, "--format=%s"]);
    assert!(!committed(&repository, "--branches").contains("Add Koyo environment"));
    assert!(!committed(&project, "--all").contains("Add Koyo environment"));
    assert!(asked.lock().is_empty());
    for refs in [&repository, &project] {
        assert_eq!(git(refs, &["for-each-ref", "refs/koyo/bases"]), "", "{}", refs.display());
    }
    assert!(!server.model.instances(ENVIRONMENTS).contains_key(&trial));
    let container = &server.model.instances(WORKTREES)[NAME];
    assert!(!container.config.contains_key("user.koyo.saved"));

    fs::write(checkout.join(".koyo/flake.nix"), "{ outputs = _: { }; description = \"x\"; }\n")
        .unwrap();
    server.client.follow_environment(&project, &made.id).unwrap();
    environment_until(&server, |environment| environment.save == Save::Unsaved);
}

#[test]
fn an_install_that_fails_as_the_environment_is_made_is_install_s_failure_at_that_step() {
    let server = Server::new("cloud-save-environment-install");
    let (project, made) = set_up(&server);
    write_koyo(&server, &server.checkout(NAME));
    server.client.follow_environment(&project, &made.id).unwrap();
    let environment = snapshot::name("monorepo", &written_tree(&server));
    fs::write(server.root.join(format!("fail-install-{environment}")), "").unwrap();

    let taker: Taker = Box::new(|_, _| Ok(()));
    server.service.save(&project, &made.id, by(), taker).unwrap();
    let failed = environment_until(&server, |environment| {
        matches!(environment.save, Save::Failed { .. })
    });
    let said = Save::Failed {
        done: Vec::new(),
        step: SaveStep::Environment,
        failure: SaveFailure::Project {
            part: ProjectPart::Install,
            detail: "install exited with 1".to_owned(),
            output: format!("installing {environment}"),
        },
    };
    assert_eq!(failed.save, said);
    let sentence = failed.save.sentence();
    assert_eq!(sentence.as_deref(), Some("Couldn't make the environment: install failed."));
    assert!(!server.model.instances(ENVIRONMENTS).contains_key(&environment));
}

#[test]
fn nix_failing_on_the_written_koyo_says_what_it_said_as_the_project_s_failure() {
    let server = Server::new("cloud-save-nix");
    let (project, made) = set_up(&server);
    write_koyo(&server, &server.checkout(NAME));
    server.client.follow_environment(&project, &made.id).unwrap();
    written_tree(&server);
    let said = "error: flake 'path:/work/.koyo' does not provide attribute 'devShells'";
    fs::write(server.root.join("fail-develop"), format!("{said}\n")).unwrap();

    let taker: Taker = Box::new(|_, _| Ok(()));
    server.service.save(&project, &made.id, by(), taker).unwrap();
    let failed = environment_until(&server, |environment| {
        matches!(environment.save, Save::Failed { .. })
    });
    let nix = Save::Failed {
        done: Vec::new(),
        step: SaveStep::Environment,
        failure: SaveFailure::Project {
            part: ProjectPart::Nix,
            detail: "nix print-dev-env exited with 1".to_owned(),
            output: said.to_owned(),
        },
    };
    assert_eq!(failed.save, nix);
}

#[test]
fn koyo_s_own_work_failing_says_why_in_a_line() {
    let server = Server::new("cloud-save-koyo");
    let mac = mac_service(&server);
    let (project, made) = set_up(&server);
    let elsewhere = git(&server.mac, &["commit-tree", "main^{tree}", "-p", "main", "-m", "Mine"]);
    git(&server.mac, &["branch", ENVIRONMENT_BRANCH, elsewhere.trim()]);
    write_koyo(&server, &server.checkout(NAME));
    server.client.follow_environment(&project, &made.id).unwrap();
    written_tree(&server);

    let asked = Arc::new(Mutex::new(Vec::new()));
    server.service.save(&project, &made.id, by(), taken_by(&mac, &project, &asked)).unwrap();
    let failed = environment_until(&server, |environment| {
        matches!(environment.save, Save::Failed { .. })
    });
    let Save::Failed {
        step,
        failure: SaveFailure::Koyo { why },
        ..
    } = &failed.save
    else {
        panic!("{:?}", failed.save);
    };
    assert_eq!(*step, SaveStep::Branch);
    assert!(why.starts_with("! [rejected]") && why.ends_with("(non-fast-forward)"), "{why}");
    let sentence = failed.save.sentence().unwrap();
    assert!(!sentence.contains('\n'), "{sentence}");
}

#[test]
fn services_that_don_t_come_up_in_the_trial_fail_their_step_before_start_runs() {
    let server = Server::new("cloud-save-services");
    let (project, made) = set_up(&server);
    write_koyo(&server, &server.checkout(NAME));
    server.client.follow_environment(&project, &made.id).unwrap();
    let trial = format!("{}-trial", snapshot::name("monorepo", &written_tree(&server)));
    fs::write(server.root.join(format!("fail-services-{trial}")), "").unwrap();

    let taker: Taker = Box::new(|_, _| Ok(()));
    server.service.save(&project, &made.id, by(), taker).unwrap();
    let failed = environment_until(&server, |environment| {
        matches!(environment.save, Save::Failed { .. })
    });
    let said = Save::Failed {
        done: vec![SaveStep::Environment, SaveStep::Container, SaveStep::Install],
        step: SaveStep::Services,
        failure: SaveFailure::Project {
            part: ProjectPart::Services,
            detail: "docker compose up exited with 1".to_owned(),
            output: "Error response from daemon: pull access denied for koyo-fixture/absent, repository does not exist or may require 'docker login'".to_owned(),
        },
    };
    assert_eq!(failed.save, said);
    assert!(!server.checkout(&trial).join("started").exists(), "start ran");
}

#[test]
fn a_save_of_an_environment_the_server_has_never_says_it_s_made() {
    let server = Server::new("cloud-save-found");
    let (main, docs) = server.create_from_mac("docs", from_main(), &[]).unwrap();
    server.until(&main, &docs, running);
    let (project, made) = set_up(&server);
    write_koyo(&server, &server.checkout(NAME));
    server.client.follow_environment(&project, &made.id).unwrap();
    let environment = snapshot::name("monorepo", &written_tree(&server));
    let lock = server.service.cloud.environments.lock(&environment);
    let looking = lock.lock();

    let taker: Taker = Box::new(|_, _| Ok(()));
    server.service.save(&project, &made.id, by(), taker).unwrap();
    let first = server.service.saving_now(&made.id).unwrap();
    assert!(at(&first, &[], SaveStep::Container), "its first step: {first:?}");
    let saving = environment_until(&server, |now| matches!(now.save, Save::Saving { .. }));
    assert!(at(&saving.save, &[], SaveStep::Container), "{:?}", saving.save);
    drop(looking);
    let said = Mutex::new(Vec::new());
    let ended = environment_until(&server, |now| {
        said.lock().push(now.save.clone());
        matches!(now.save, Save::Saved | Save::Failed { .. })
    });
    assert_eq!(ended.save, Save::Saved);
    let making = |save: &Save| match save {
        Save::Saving { done, step, .. } | Save::Failed { done, step, .. } => {
            done.iter().chain([step]).any(|step| *step == SaveStep::Environment)
        }
        Save::Unsaved | Save::Saved => false,
    };
    assert!(!said.lock().iter().any(making), "{:?}", said.lock());
    let made_environment = (server.standin.changes().into_iter())
        .filter(|request| request.method == "POST" && request.path() == "/1.0/instances")
        .filter(|request| request.json()["name"] == environment.as_str())
        .count();
    assert_eq!(made_environment, 1);
}
