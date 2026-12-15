//! A project's environment set up: its worktree made from a base with no
//! `.koyo/`, in a container copied from the project's empty environment; and what the project
//! has, then what the agent writes in `.koyo/`, followed, from while its container is made. Its
//! **Save** is `save`'s.

use std::collections::BTreeMap;

use koyo_incus::testing::Request;
use koyo_workspace_control::{
    ComposeService, Dependency, ENVIRONMENT_BRANCH, Environment, KoyoYml, Nix, Package, Part, Save,
    SaveStep, Written,
};

use super::*;
use crate::editor::Install;
use crate::cloud::environment::save::Taker;

mod save;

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
    let followed = server.environment.lock();
    let (states, _following) = followed.as_ref().unwrap();
    loop {
        match states.recv_deadline(deadline) {
            Ok(environment) if holds(&environment) => return environment,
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
/// repository at `project`, fetched as `TakeBranch` fetches it, and notes each branch it's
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
        editor: Install {
            tree: None,
            idle: crate::editor::IDLE_STOP,
            listens: crate::editor::LISTENS_WITHIN,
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
    server.follow_environment(&project, &made.id);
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
    server.follow_environment(&project, &made.id);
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
