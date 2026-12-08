//! A worktree's container made end to end (`docs/cloud.md` 3.5, 6.1, claims 5 and 7), against a
//! stand-in Incus that keeps what it's asked to make and runs every exec for real here, as the
//! test's user, its files this machine's (`koyo_incus::testing::Model::here`), so every container
//! shares the test's one folder: one repository, one home (design 7). A login shell starts
//! through `setsid`, which macOS lacks, so these run in Linux alone (`script/linux`).
//!
//! The server is a machine of 2 GiB, which the preparation finds too small, so it never reaches
//! the network check or the base's build, which need the network: the test makes Koyo's
//! projects, their profiles and the base itself, then says Cloud is ready. Stubs stand in for what
//! a real container has: `nix` in the home's profile, which prints `export FROM_FLAKE=1`, and the
//! home's `.profile`, which loads Koyo's profile as the base's `/etc/profile.d` hook does. Each
//! step the test watches waits at a gate of its own, a FIFO a stub reads a line from, so the
//! listing is read while that step is under way.

use std::fs;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use koyo_gateway_control::GatewayDir;
use koyo_incus::testing::{Container, Model, Standin};
use koyo_incus::{Client, Config, Devices, Resources};
use koyo_place::Layout;
use koyo_workspace_control::{
    Client as Workspace, Cloud, Code, ContainerState, ContainerStep, Failure, FetchId, Head,
    Identity, Key, Notice, Readiness, Ref, Sending, Start, WorkspaceDir, Worktree,
};
use serde_json::json;

use crate::agents::Agents;
use crate::cloud::base;
use crate::cloud::environment::snapshot;
use crate::cloud::objects::{self, Profile};
use crate::cloud::prepare::{ENVIRONMENTS, WORKTREES};
use crate::config::Own;
use crate::connection;
use crate::host::Host;
use crate::moves::base::Sent;
use crate::service::{Reach, Service};
use crate::store::Store;
use crate::terminals::Terminals;

/// The server's name.
const SERVER: &str = "vmi3823688";
/// How long a step the test waits for may take.
const WAIT: Duration = Duration::from_secs(60);
/// What the ticked `.env` holds, which no command line may carry.
const SECRET: &str = "SECRET=tick-me-4471";
/// What the unticked `.env.production` holds, which never leaves this Mac.
const PRODUCTION: &str = "DATABASE=prod-never-9823";

/// A server: the stand-in, its containers' layout, the service, and a client of it; and this Mac's
/// repository of the project, which sends the base.
struct Server {
    model: Arc<Model>,
    standin: Standin,
    root: PathBuf,
    layout: Layout,
    data: PathBuf,
    service: Arc<Service>,
    client: Workspace,
    notices: Receiver<Notice>,
    mac: PathBuf,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let ran = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).into_owned()
}

fn folder(root: &Path, name: &str) -> String {
    let folder = root.join(name);
    fs::create_dir_all(&folder).unwrap();
    folder.into_os_string().into_string().unwrap()
}

fn script(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    let ran = Command::new("chmod").arg("+x").arg(path).status().unwrap();
    assert!(ran.success());
}

fn stopped(snapshots: Vec<koyo_incus::testing::Snapshot>) -> Container {
    Container {
        status: "Stopped".to_owned(),
        profiles: vec!["koyo".to_owned()],
        config: Config::from([("boot.autostart".to_owned(), "false".to_owned())]),
        devices: Devices::new(),
        source: json!({ "type": "image", "alias": "debian/13" }),
        last_used_at: None,
        snapshots,
    }
}

impl Server {
    fn new(name: &str) -> Server {
        let resources = Resources {
            cores: 2,
            memory: 2 << 30,
        };
        let model = Model::here("6.0.4", resources);
        let standin = Standin::model(name, &model).unwrap();
        let root = standin.socket.with_file_name("server");
        fs::create_dir(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let layout = Layout {
            work: folder(&root, "work"),
            home: folder(&root, "home"),
            records: folder(&root, "records"),
        };
        let data = PathBuf::from(folder(&root, "data"));
        let gates = folder(&root, "gates");
        let nix = Path::new(&layout.home).join(".nix-profile/bin/nix");
        let gate = format!("{gates}/\"$(basename \"$PWD\")\"-develop");
        script(&nix, &format!(
            "#!/bin/sh\nif [ -p {gate} ]; then read _ < {gate}; fi\necho 'export FROM_FLAKE=1'\n"
        ));
        fs::write(Path::new(&layout.home).join(".profile"), ". \"$HOME/.koyo/profile\"\n").unwrap();
        let client = |project: &str| Client::new(&standin.socket, project);
        let profile = Profile { config: Config::new(), devices: Devices::new() };
        for project in [WORKTREES, ENVIRONMENTS] {
            objects::project(&client(project), &profile).unwrap();
        }
        let ready = koyo_incus::testing::Snapshot {
            name: base::SNAPSHOT.to_owned(),
            config: Config::from([("boot.autostart".to_owned(), "false".to_owned())]),
            devices: Devices::new(),
        };
        model.add_instance(ENVIRONMENTS, &base::name(), stopped(vec![ready]));

        let dir = WorkspaceDir::at(root.join("workspace"));
        fs::create_dir(dir.root()).unwrap();
        let service = start_service(&root, &dir, &standin, &layout);
        let (client, notices) = connect(&service);
        let mac = mac(&root, &gates);
        Server { model, standin, root, layout, data, service, client, notices, mac }
    }

    /// The checkout of the worktree whose container is `name`.
    fn checkout(&self, name: &str) -> PathBuf {
        Path::new(&self.layout.work).join(name)
    }

    /// Lets the step `step` of the checkout `name` go on once it comes to its gate, on a thread
    /// of its own, as opening the gate waits for it.
    fn release(&self, name: &str, step: &str) {
        let gate = self.root.join("gates").join(format!("{name}-{step}"));
        std::thread::spawn(move || fs::write(gate, "go\n").unwrap());
    }

    /// Has `name`'s `step` wait at a gate of its own.
    fn gate(&self, name: &str, step: &str) {
        let gate = self.root.join("gates").join(format!("{name}-{step}"));
        assert!(Command::new("mkfifo").arg(&gate).status().unwrap().success());
    }

    /// Makes the worktree `called` of the project from `start`, read on this Mac, with `files`
    /// along, as the server does once this Mac sent them.
    fn create_from_mac(
        &self,
        called: &str,
        start: Start,
        files: &[&str],
    ) -> Result<(PathBuf, Worktree), Failure> {
        let fetch = FetchId(crate::store::minted());
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        let mac = koyo_git::Repo::open(&koyo_git::Place::Here, &self.mac).unwrap();
        mac.carry_sent(&self.mac, &fetch.0, &files).unwrap();
        let sent = Sent {
            key: &key(),
            name: called.to_owned(),
            start,
            sending: Sending {
                name: "monorepo".to_owned(),
                origin: None,
                identity: Some(Identity {
                    name: "Ada".to_owned(),
                    email: "ada@example.com".to_owned(),
                }),
            },
            fetch: fetch.clone(),
            files: !files.is_empty(),
        };
        let words = ["upload-pack".as_ref(), self.mac.as_os_str()];
        let created = self.service.container_from_sent(sent, (Path::new("git"), &words));
        mac.forget_sent(&fetch.0).unwrap();
        created.map(|created| (created.project.path, created.worktree))
    }

    /// The worktree `id` of `project` as it's listed once `holds` holds of it, following the
    /// project's worktrees until then.
    fn until(&self, project: &Path, id: &Worktree, holds: impl Fn(&Worktree) -> bool) -> Worktree {
        let deadline = Instant::now() + WAIT;
        self.client.follow(project).unwrap();
        loop {
            let listed = self.client.worktrees(project).unwrap().worktrees;
            let found = listed.into_iter().find(|worktree| worktree.id == id.id);
            if let Some(found) = found.clone().filter(&holds) {
                return found;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "{} never got there: {found:?}", id.id);
            drop(self.notices.recv_timeout(left));
        }
    }
}

/// The project's key, as its remote gives it.
fn key() -> Key {
    Key::Remote {
        remote: "github.com/owner/monorepo".to_owned(),
    }
}

/// The service of `dir`, on the server laid out as `layout`, once its preparation has ended, and
/// Cloud said ready.
fn start_service(root: &Path, dir: &WorkspaceDir, standin: &Standin, layout: &Layout) -> Arc<Service> {
    let host = Host {
        name: SERVER.to_owned(),
        home: root.join("host-home"),
        shell: PathBuf::from("/bin/sh"),
        data_dir: root.join("data"),
        waits_for_login: false,
    };
    let reach = Reach {
        terminals: Terminals::new(root.join("t.sock"), "1.0.0".into()),
        agents: Agents::new(root.join("a.sock"), "1.0.0".into()),
        gateway: GatewayDir::at(root.join("gateway")),
        incus: standin.socket.clone(),
        layout: layout.clone(),
        own: Own {
            program: root.join("install").join("current").join("koyo"),
            words: Vec::new(),
        },
    };
    let service = Service::new("1.0.0".into(), host, Store::load(dir).unwrap(), reach).unwrap();
    let (client, notices) = connect(&service);
    let mut cloud = client.follow_cloud().unwrap();
    let deadline = Instant::now() + WAIT;
    while matches!(cloud.readiness, Readiness::Preparing { .. }) {
        match notices.recv_deadline(deadline).unwrap() {
            Notice::Cloud(now) => cloud = now,
            _ => {}
        }
    }
    let ready = Cloud {
        readiness: Readiness::Ready,
        ..cloud
    };
    service.say_cloud(&ready, false);
    service
}

/// A client of `service`, each connection served in this process, and its notices.
fn connect(service: &Arc<Service>) -> (Workspace, Receiver<Notice>) {
    static NEXT: AtomicU64 = AtomicU64::new(100);
    let serving = Arc::clone(service);
    let client = Workspace::over(
        move || {
            let (client, served) = UnixStream::pair()?;
            connection::spawn(&serving, served, NEXT.fetch_add(1, Ordering::Relaxed))?;
            Ok(client)
        },
        "1.0.0",
    );
    let notices = client.subscribe();
    (client, notices)
}

/// This Mac's repository of the project: its `.koyo/`, whose `install` and `start` each wait at
/// their gate, and its ignored `.env` and `.env.production`.
fn mac(root: &Path, gates: &str) -> PathBuf {
    let mac = PathBuf::from(folder(root, "mac"));
    git(&mac, &["init", "--quiet", "-b", "main"]);
    let gate = |step: &str| format!("{gates}/\"$(basename \"$PWD\")\"-{step}");
    let yml = format!(
        "install: |\n  echo \"$FROM_FLAKE\" > installed\n  if [ -p {install} ]; then read _ < {install}; fi\n  if [ -e {fail}-\"$(basename \"$PWD\")\" ]; then exit 1; fi\nstart: |\n  if [ -p {start} ]; then read _ < {start}; fi\n  echo started > started\n",
        install = gate("install"),
        start = gate("start"),
        fail = root.join("fail-install").display(),
    );
    fs::create_dir(mac.join(".koyo")).unwrap();
    fs::write(mac.join(".koyo/koyo.yml"), yml).unwrap();
    fs::write(mac.join(".koyo/flake.nix"), "{ outputs = _: { }; }\n").unwrap();
    fs::write(mac.join(".gitignore"), ".env*\ninstalled\nstarted\n").unwrap();
    git(&mac, &["add", "."]);
    git(&mac, &["commit", "--quiet", "-m", "first"]);
    fs::write(mac.join(".env"), format!("{SECRET}\n")).unwrap();
    fs::write(mac.join(".env.production"), format!("{PRODUCTION}\n")).unwrap();
    mac
}

/// A new branch named after the worktree, from `main`.
fn from_main() -> Start {
    Start::NewBranch {
        base: Ref::Local {
            branch: "main".into(),
        },
        prefix: None,
    }
}

fn working(step: ContainerStep) -> impl Fn(&Worktree) -> bool {
    move |worktree| worktree.container == Some(ContainerState::Working { step })
}

fn running(worktree: &Worktree) -> bool {
    worktree.container == Some(ContainerState::Running)
}

#[test]
fn a_worktree_s_container_is_made_step_by_step_with_the_ticked_files_alone() {
    let server = Server::new("cloud-making");
    let name = "monorepo-fix-login";
    let tree = git(&server.mac, &["rev-parse", "HEAD:.koyo"]);
    let environment = snapshot::name("monorepo", tree.trim());
    server.gate(&environment, "install");
    for step in ["develop", "install", "start"] {
        server.gate(name, step);
    }

    let (project, made) = server.create_from_mac("Fix Login", from_main(), &[".env"]).unwrap();
    assert_eq!(made.path, server.checkout(name));
    assert_eq!(made.head, Head::Branch("fix-login".into()));
    assert!(working(ContainerStep::Environment)(&made), "{made:?}");
    server.until(&project, &made, working(ContainerStep::Environment));
    server.release(&environment, "install");
    server.until(&project, &made, working(ContainerStep::Container));
    server.release(name, "develop");
    server.until(&project, &made, working(ContainerStep::Install));
    server.release(name, "install");
    server.until(&project, &made, working(ContainerStep::Start));
    server.release(name, "start");
    let listed = server.until(&project, &made, running);
    assert_eq!(listed.head, Head::Branch("fix-login".into()));

    let checkout = server.checkout(name);
    assert_eq!(git(&checkout, &["branch", "--show-current"]).trim(), "fix-login");
    assert_eq!(fs::read_to_string(checkout.join("installed")).unwrap(), "1\n");
    assert_eq!(fs::read_to_string(checkout.join("started")).unwrap(), "started\n");
    assert_eq!(fs::read_to_string(checkout.join(".env")).unwrap(), format!("{SECRET}\n"));
    assert!(!checkout.join(".env.production").exists());
    let shared = git(&project, &["cat-file", "--batch-all-objects", "--batch"]);
    assert!(!shared.contains(SECRET) && !shared.contains(PRODUCTION));
    let own = server.root.join("workspace/makings");
    assert_eq!(fs::read_dir(own).map(Iterator::count).unwrap_or(0), 0);
    let repository = server.layout.repository();
    let config = format!("{repository}/config");
    assert_eq!(git(&server.root, &["config", "--file", &config, "user.email"]).trim(), "ada@example.com");
    assert!(git(Path::new(&repository), &["for-each-ref", "refs/koyo/bases"]).is_empty());
    assert!(git(&project, &["for-each-ref", "refs/koyo"]).is_empty());

    let instances = server.model.instances(WORKTREES);
    let container = &instances[name];
    assert_eq!(
        container.source,
        json!({"type": "copy", "source": format!("{environment}/ready"),
            "project": ENVIRONMENTS})
    );
    assert_eq!(container.config["boot.autostart"], "true");
    assert_eq!(container.config["user.koyo.project"], "remote:github.com/owner/monorepo");
    assert_eq!(container.config["user.koyo.worktree"], made.id.0);
    assert!(!container.config.contains_key("user.koyo.used"), "{:?}", container.config);
    assert_eq!(
        container.config.get("user.koyo.started"),
        container.last_used_at.as_ref()
    );
    let devices: Vec<&str> = container.devices.keys().map(String::as_str).collect();
    assert_eq!(devices, [
        "koyo-harness-local-bin",
        "koyo-harness-local-share-claude",
        "koyo-harness-opencode-bin",
        "koyo-install",
        "koyo-reports",
        "koyo-repository",
    ]);
    let repository_share = &container.devices["koyo-repository"];
    assert_eq!(repository_share["source"], project.to_str().unwrap());
    assert_eq!(repository_share["readonly"], "true");
    let reports = &container.devices["koyo-reports"];
    let agents = server.data.join("agents");
    assert_eq!(reports["listen"], format!("unix:{}", agents.join("host.sock").display()));
    let socket = agents.join("containers").join(format!("{name}.sock"));
    assert_eq!(reports["connect"], format!("unix:{}", socket.display()));
    assert_eq!(server.root.join("install").display().to_string(), container.devices["koyo-install"]["source"]);
    let environments = server.model.instances(ENVIRONMENTS);
    let made_from = &environments[&environment];
    assert_eq!(made_from.status, "Stopped");
    assert_eq!(made_from.config["boot.autostart"], "false");
    assert!(made_from.config.contains_key("user.koyo.used"));
    assert_eq!(made_from.snapshots.len(), 1);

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

    let execs = server.standin.execs();
    let (as_root, as_koyo): (Vec<_>, Vec<_>) = execs.iter().partition(|exec| exec.user == 0);
    let mkdir = ["mkdir", "-p", "--", agents.to_str().unwrap()];
    assert_eq!(as_root.iter().map(|exec| &exec.argv[..]).collect::<Vec<_>>(), [mkdir]);
    assert_eq!(as_root[0].instance, environment);
    for exec in as_koyo {
        assert_eq!((exec.user, exec.group), (1000, 1000), "{exec:?}");
        assert!([name, environment.as_str()].contains(&exec.instance.as_str()), "{exec:?}");
    }
    server.standin.assert_nothing_in_argv(&[SECRET, PRODUCTION]);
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

    let second = server.client.create_worktree(&project, "docs", from_main()).unwrap();
    assert_eq!(second.path, server.checkout("monorepo-docs"));
    server.until(&project, &second, running);
    assert_eq!(copies(&server), 1);
    let listed = server.client.worktrees(&project).unwrap().worktrees;
    let mut heads: Vec<&Head> = listed.iter().map(|worktree| &worktree.head).collect();
    heads.sort_by_key(|head| format!("{head:?}"));
    assert_eq!(heads, [&Head::Branch("docs".into()), &Head::Branch("fix-login".into())]);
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
    let detail = "install exited with 1".to_owned();
    let step = ContainerStep::Install;
    assert_eq!(failed.container, Some(ContainerState::Failed { step, detail }));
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
