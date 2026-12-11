//! A project's environment set up (`docs/cloud.md` 4.2): its worktree made from a base with no
//! `.koyo/`, in a container copied from the project's empty environment; what the project has,
//! then what the agent writes in `.koyo/`, followed, from while its container is made; and
//! **Save**, which makes the environment from scratch, tries it in a container of its own and
//! saves it on `koyo/environment` in the container's repository and the server's, which a second
//! service, as this Mac's, takes, saying the steps it took as it goes; or says which step failed,
//! after which steps, and its output, committing nothing; and a save of an environment the server
//! has says only its trial; services that don't come up in the trial fail its start, saying so,
//! before `start` runs.

use std::collections::BTreeMap;

use koyo_incus::testing::Request;
use koyo_workspace_control::{
    ComposeService, Dependency, ENVIRONMENT_BRANCH, Environment, KoyoYml, Nix, Package, Part, Save,
    SaveStep, Written,
};

use super::*;
use crate::cloud::environment::save::Taker;

/// The container of the worktree the environment is set up in.
const NAME: &str = "monorepo-environment";

/// A branch `plain` of this Mac's repository: `main` without `.koyo/`, with a README.
fn plain(server: &Server) -> Ref {
    let folder = server.root.join("plain");
    let path = folder.to_str().unwrap();
    git(&server.mac, &["worktree", "add", "--quiet", "-b", "plain", path, "main"]);
    git(&folder, &["rm", "-r", "--quiet", ".koyo"]);
    fs::write(folder.join("README.md"), "monorepo\n").unwrap();
    git(&folder, &["add", "README.md"]);
    git(&folder, &["commit", "--quiet", "-m", "No environment"]);
    git(&server.mac, &["worktree", "remove", path]);
    Ref::Local {
        branch: "plain".into(),
    }
}

/// The worktree the environment is set up in, from [`plain`], with `.env` along, once its
/// container runs: its project and the worktree as it's listed.
fn set_up(server: &Server) -> (PathBuf, Worktree) {
    let base = plain(server);
    let (project, made) = server.set_up_from_mac(base, &[".env"]).unwrap();
    let listed = server.until(&project, &made, running);
    (project, listed)
}

/// Writes this Mac's `.koyo/` into the checkout `checkout`, as the agent would.
fn write_koyo(server: &Server, checkout: &Path) {
    fs::create_dir_all(checkout.join(".koyo")).unwrap();
    for file in ["koyo.yml", "flake.nix", "flake.lock"] {
        let from = server.mac.join(".koyo").join(file);
        fs::copy(from, checkout.join(".koyo").join(file)).unwrap();
    }
}

/// The environment of the worktree being set up as it's sent once `holds` holds of it.
fn environment_until(server: &Server, holds: impl Fn(&Environment) -> bool) -> Environment {
    let deadline = Instant::now() + WAIT;
    loop {
        match server.notices.recv_deadline(deadline) {
            Ok(Notice::Environment(followed)) if holds(&followed.environment) => {
                return followed.environment;
            }
            Ok(_) => {}
            Err(error) => panic!("the environment never got there: {error}"),
        }
    }
}

/// The id of the tree of the `.koyo/` the worktree being set up has written, as it's sent once
/// it's read.
fn written_tree(server: &Server) -> String {
    let written = environment_until(server, |environment| environment.written.tree.is_some());
    written.written.tree.unwrap()
}

/// `git status` in `dir`.
fn status(dir: &Path) -> String {
    git(dir, &["status", "--porcelain=v1", "-uall"])
}

/// What has `mac`, as this Mac's service, take a branch of the project from the server's
/// repository at `project`, fetched as `branches.take` fetches it, and notes each branch it's
/// asked to take in `asked`.
fn taken_by(mac: &Arc<Service>, project: &Path, asked: &Arc<Mutex<Vec<String>>>) -> Taker {
    let (mac, project, asked) = (Arc::clone(mac), project.to_owned(), Arc::clone(asked));
    Box::new(move |key, branch| {
        asked.lock().push(branch.to_owned());
        let fetch = FetchId(crate::store::minted());
        let words = ["upload-pack".as_ref(), project.as_os_str()];
        (mac.take_branch_through(key, branch, &fetch, (Path::new("git"), &words)))
            .map_err(|failure| failure.message)
    })
}

/// A second service, as this Mac's, with this Mac's repository of the project, known by the
/// project's key, which this Mac minted.
fn mac_service(server: &Server) -> Arc<Service> {
    let root = server.root.join("mac-host");
    let layout = Layout {
        work: folder(&root, "work"),
        home: folder(&root, "home"),
    };
    let dir = WorkspaceDir::at(root.join("workspace"));
    fs::create_dir(dir.root()).unwrap();
    let host = Host {
        name: "mini".to_owned(),
        home: root.join("home"),
        shell: PathBuf::from("/bin/sh"),
        data_dir: root.join("data"),
        waits_for_login: false,
    };
    let reach = Reach {
        terminals: Terminals::new(root.join("t.sock"), "1.0.0".into()),
        agents: Agents::new(root.join("a.sock"), "1.0.0".into()),
        gateway: GatewayDir::at(root.join("gateway")),
        incus: root.join("incus.sock"),
        meminfo: root.join("meminfo"),
        layout,
        own: Own {
            program: root.join("koyo"),
            words: Vec::new(),
        },
    };
    let mut store = Store::load(&dir).unwrap();
    store.adopt(&server.mac, &key()).unwrap();
    Service::new("1.0.0".into(), host, store, reach).unwrap()
}

#[test]
fn a_base_without_koyo_is_set_up_in_a_copy_of_the_project_s_empty_environment() {
    let server = Server::new("cloud-set-up");
    let (_, made) = set_up(&server);
    assert_eq!(made.path, server.checkout(NAME));
    assert_eq!(made.head, Head::Branch(ENVIRONMENT_BRANCH.into()));

    let empty = git(&server.mac, &["hash-object", "-t", "tree", "/dev/null"]);
    let environment = snapshot::name("monorepo", empty.trim());
    let environments = server.model.instances(ENVIRONMENTS);
    assert_eq!(environments[&environment].snapshots.len(), 1);
    let made_environments = (server.standin.changes().into_iter())
        .filter(|request| request.method == "POST")
        .filter(|request| request.target == format!("/1.0/instances?project={ENVIRONMENTS}"))
        .count();
    assert_eq!(made_environments, 1);
    let container = &server.model.instances(WORKTREES)[NAME];
    let source = json!({"type": "copy", "source": format!("{environment}/ready"),
        "project": ENVIRONMENTS});
    assert_eq!(container.source, source);

    let checkout = server.checkout(NAME);
    assert_eq!(git(&checkout, &["branch", "--show-current"]).trim(), ENVIRONMENT_BRANCH);
    assert_eq!(fs::read_to_string(checkout.join(".env")).unwrap(), format!("{SECRET}\n"));
    assert!(!checkout.join(".koyo").exists() && !checkout.join("installed").exists());
    let home = Path::new(&server.layout.home);
    assert_eq!(fs::read_to_string(home.join(".koyo/environment.sh")).unwrap(), "");
    let execs = server.standin.execs();
    let flake = execs.iter().find(|exec| exec.argv.iter().any(|word| word == "print-dev-env"));
    assert!(flake.is_none(), "{flake:?}");
    server.standin.assert_nothing_on_a_command_line(&[SECRET, PRODUCTION]);
}

#[test]
fn the_environment_followed_says_what_the_project_has_then_what_the_agent_writes_in_koyo() {
    let server = Server::new("cloud-set-up-follow");
    server.gate(NAME, "watch");
    let (project, made) = set_up(&server);
    server.client.follow_environment(&project, &made.id).unwrap();
    let followed = environment_until(&server, |_| true);
    let pnpm = Dependency {
        manager: "pnpm".into(),
        lockfile: "pnpm-lock.yaml".into(),
    };
    let db = ComposeService {
        name: "db".into(),
        image: Some("postgres:16".into()),
        ports: vec!["5432".into()],
    };
    let own = Written {
        dependencies: Part::Read(vec![pnpm.clone()]),
        services: Part::Read(vec![db.clone()]),
        ..Written::default()
    };
    let unsaved = |written| Environment {
        written,
        save: Save::Unsaved,
    };
    assert_eq!(followed, unsaved(own.clone()), "its lockfile and its own compose file");

    let checkout = server.checkout(NAME);
    let watched = |file: &str| {
        let line = checkout.join(".koyo").join(file).display().to_string();
        server.tell(&format!("{NAME}-watch"), &line);
    };
    fs::create_dir_all(checkout.join(".koyo")).unwrap();
    let yml = "start: make run\nprocesses:\n  web: make serve\n";
    fs::write(checkout.join(".koyo/koyo.yml"), yml).unwrap();
    watched("koyo.yml");
    let started = environment_until(&server, |environment| environment.written.tree.is_some());
    let start = KoyoYml {
        install: None,
        start: Some("make run".into()),
        processes: BTreeMap::from([("web".into(), "make serve".into())]),
    };
    let only_start = Written {
        tree: started.written.tree.clone(),
        services: Part::Read(Vec::new()),
        yml: Part::Read(start),
        ..own
    };
    assert_eq!(started, unsaved(only_start), "koyo.yml names no compose file");

    write_koyo(&server, &checkout);
    watched("flake.nix");
    let alone = started.written.tree;
    let cheap = environment_until(&server, |environment| environment.written.tree != alone);
    let flake = Nix {
        nixpkgs: Part::Read("nixos-26.11".to_owned()),
        packages: Part::Reading,
    };
    assert_eq!(cheap.written.nix, flake, "what's cheap first, the flake's packages being read");
    let written = environment_until(&server, |environment| {
        matches!(environment.written.nix.packages, Part::Read(_))
    });
    let Written {
        tree,
        nix,
        dependencies,
        services,
        yml: Part::Read(KoyoYml { install, start, .. }),
    } = written.written.clone()
    else {
        panic!("koyo.yml didn't read: {written:?}");
    };
    let koyo = git(&server.mac, &["rev-parse", "main:.koyo"]).trim().to_owned();
    assert_eq!(tree, Some(koyo));
    let package = |name: &str, version: Option<&str>| Package {
        name: name.into(),
        version: version.map(Into::into),
    };
    let packages = vec![package("nodejs", Some("22.11.0")), package("postgresql", None)];
    let nixpkgs = Part::Read("nixos-26.11".to_owned());
    assert_eq!(nix, Nix { nixpkgs, packages: Part::Read(packages) });
    assert_eq!(dependencies, Part::Read(vec![pnpm]));
    assert_eq!(services, Part::Read(vec![db]));
    assert!(install.unwrap().contains("echo \"$FROM_FLAKE\" > installed"));
    assert!(start.unwrap().contains("echo started >> started"));
    assert_eq!(written.save, Save::Unsaved);
    let written = "?? .koyo/flake.lock\n?? .koyo/flake.nix\n?? .koyo/koyo.yml\n";
    assert_eq!(status(&checkout), written);

    fs::write(checkout.join(".koyo/koyo.yml"), "install: pnpm install\n").unwrap();
    watched("koyo.yml");
    let changed = environment_until(&server, |environment| environment.written.tree != tree);
    let kept = matches!(changed.written.nix.packages, Part::Read(_));
    assert!(kept, "the packages read last kept while they're read again: {changed:?}");
}

#[test]
fn the_environment_followed_while_its_container_is_made_is_read_once_it_runs() {
    let server = Server::new("cloud-set-up-making");
    server.gate(NAME, "start");
    let main = Ref::Local {
        branch: "main".into(),
    };
    let (project, made) = server.set_up_from_mac(main, &[]).unwrap();
    server.until(&project, &made, working(ContainerStep::Start));
    server.client.follow_environment(&project, &made.id).unwrap();
    let followed = environment_until(&server, |_| true);
    assert_eq!(followed.written, Written::default(), "nothing is there yet");

    server.pass(&format!("{NAME}-start"));
    let read = environment_until(&server, |environment| environment.written.tree.is_some());
    let pnpm = Dependency {
        manager: "pnpm".into(),
        lockfile: "pnpm-lock.yaml".into(),
    };
    assert_eq!(read.written.dependencies, Part::Read(vec![pnpm]));
}

/// The execs the stand-in was asked to run in the container `name` among `asked`, and the files
/// of its checkout `checkout` it was asked to read.
fn execs_and_reads(asked: &[Request], name: &str, checkout: &Path) -> (usize, usize) {
    let asking = |method: &'static str, path: String| {
        (asked.iter()).filter(move |request| request.method == method && request.path() == path)
    };
    let instance = format!("/1.0/instances/{name}");
    let in_checkout = |request: &&Request| {
        (request.query("path")).is_some_and(|path| Path::new(&path).starts_with(checkout))
    };
    let execs = asking("POST", format!("{instance}/exec")).count();
    (execs, asking("GET", format!("{instance}/files")).filter(in_checkout).count())
}

#[test]
fn one_read_of_the_environment_is_one_exec_in_its_container_and_reads_no_file_of_it() {
    let server = Server::new("cloud-set-up-read");
    let (_, made) = set_up(&server);
    let checkout = server.checkout(NAME);
    write_koyo(&server, &checkout);
    server.service.cloud.keepers.stand_aside(NAME);
    let before = server.standin.requests().len();
    let mut read = server.service.environment_of(&made.id, NAME).unwrap();
    while read.more() {}
    let packages = read.now().written.nix.packages;
    assert!(matches!(packages, Part::Read(_)), "{packages:?}");
    let asked = server.standin.requests();
    assert_eq!(execs_and_reads(&asked[before..], NAME, &checkout), (1, 0));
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
    server.gate(&environment, "install");
    let trial = format!("{environment}-trial");
    server.gate(&trial, "start");

    let asked = Arc::new(Mutex::new(Vec::new()));
    server.service.save(&project, &made.id, taken_by(&mac, &project, &asked)).unwrap();
    let saving = Save::Saving {
        done: Vec::new(),
        step: SaveStep::Environment,
    };
    environment_until(&server, |environment| environment.save == saving);
    let again = server.service.save(&project, &made.id, taken_by(&mac, &project, &asked));
    assert_eq!(again.unwrap_err().message, "Its environment is being saved.");
    server.pass(&format!("{environment}-install"));
    let starting = Save::Saving {
        done: vec![SaveStep::Environment, SaveStep::Container, SaveStep::Install],
        step: SaveStep::Start,
    };
    environment_until(&server, |environment| environment.save == starting);
    server.pass(&format!("{trial}-start"));
    let saved = environment_until(&server, |environment| environment.save == Save::Saved);
    assert_eq!(saved.written.tree.unwrap(), tree);

    let repository = PathBuf::from(server.layout.repository());
    let branch = format!("refs/heads/{ENVIRONMENT_BRANCH}");
    let commit = tip(&repository, &branch).unwrap();
    let said = git(&repository, &["log", "-1", "--format=%an <%ae>%n%s%n%P", &commit]);
    assert_eq!(said, format!("Ada <ada@example.com>\nAdd Koyo environment\n{base}\n"));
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
    server.service.save(&project, &made.id, never).unwrap();
    let failed = environment_until(&server, |environment| {
        matches!(environment.save, Save::Failed { .. })
    });
    let said = Save::Failed {
        done: vec![SaveStep::Environment, SaveStep::Container],
        step: SaveStep::Install,
        detail: "install exited with 1".to_owned(),
        output: format!("installing {trial}"),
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
fn services_that_don_t_come_up_in_the_trial_fail_its_start_before_start_runs() {
    let server = Server::new("cloud-save-services");
    let (project, made) = set_up(&server);
    write_koyo(&server, &server.checkout(NAME));
    server.client.follow_environment(&project, &made.id).unwrap();
    let trial = format!("{}-trial", snapshot::name("monorepo", &written_tree(&server)));
    fs::write(server.root.join(format!("fail-services-{trial}")), "").unwrap();

    let taker: Taker = Box::new(|_, _| Ok(()));
    server.service.save(&project, &made.id, taker).unwrap();
    let failed = environment_until(&server, |environment| {
        matches!(environment.save, Save::Failed { .. })
    });
    let said = Save::Failed {
        done: vec![SaveStep::Environment, SaveStep::Container, SaveStep::Install],
        step: SaveStep::Start,
        detail: "docker compose up exited with 1".to_owned(),
        output: "Error response from daemon: pull access denied for postgres".to_owned(),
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
    server.service.save(&project, &made.id, taker).unwrap();
    let saving = environment_until(&server, |now| matches!(now.save, Save::Saving { .. }));
    let container = Save::Saving {
        done: Vec::new(),
        step: SaveStep::Container,
    };
    assert_eq!(saving.save, container);
    drop(looking);
    let said = Mutex::new(Vec::new());
    let ended = environment_until(&server, |now| {
        said.lock().push(now.save.clone());
        matches!(now.save, Save::Saved | Save::Failed { .. })
    });
    assert_eq!(ended.save, Save::Saved);
    let making = |save: &Save| match save {
        Save::Saving { done, step } | Save::Failed { done, step, .. } => {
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
