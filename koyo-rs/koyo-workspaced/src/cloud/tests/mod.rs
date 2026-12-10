//! The preparation for Cloud against a stand-in Incus that keeps what it's asked to make
//! (`koyo_incus::testing::Model`), on a machine of the test's cores, kernel's memory and free
//! disk, the wait for a container to be up, its network check and the base's recipe exiting as
//! the test says, but the wait failing in a container whose system hasn't said it runs (`guest`);
//! how a container Koyo starts says its system runs (`ready`); and the preparation after the
//! server's boot, which waits for Incus to start its containers (`boot`).

mod boot;
mod guest;
mod ready;

use std::collections::BTreeMap;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use koyo_incus::testing::{Container, Model, Program, Scratch, Standin};
use koyo_incus::{Client, Config, Devices, Resources};
use koyo_workspace_control::{Check, Cloud, Pool, Readiness, Step, Unready};
use parking_lot::Mutex;
use serde_json::json;

use super::check::CHECKER;
use super::prepare::{self, ENVIRONMENTS, Incus, WORKTREES};
use super::{base, objects};
pub(super) use guest::{offline, said_it_runs, waits_for_up};

const GIB: u64 = 1 << 30;
const GB: u64 = 1_000_000_000;
/// `vmi3823688`, as Incus counts it.
const SERVER: Resources = Resources { cores: 8 };
/// The memory `vmi3823688`'s kernel has, as `free -b` says it, its `MemTotal` of 24615728 kB:
/// the 24 GiB installed, which Incus counts, less what the firmware and the kernel keep.
const MEMORY: u64 = 25_206_505_472;
/// The space free on `vmi3823688`'s `/var/lib/incus`, as `df` says it.
const FREE: u64 = 300_368_371_712;

/// The names of `instance`'s snapshots, in the order they were taken.
fn snapshots(instance: &Container) -> Vec<&str> {
    (instance.snapshots.iter()).map(|snapshot| snapshot.name.as_str()).collect()
}

fn settings(pairs: &[(&str, &str)]) -> Config {
    (pairs.iter())
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

/// A stand-in Incus, the wait for a container it starts to be up exiting with `up`, its network
/// check with `network` and the base's recipe with `recipe`, each saying an error when it fails.
struct Server {
    model: Arc<Model>,
    standin: Standin,
    up: Arc<AtomicI32>,
    network: Arc<AtomicI32>,
    recipe: Arc<AtomicI32>,
    free: u64,
    memory: u64,
}

impl Server {
    fn new(name: &str, resources: Resources) -> Server {
        let up = Arc::new(AtomicI32::new(0));
        let network = Arc::new(AtomicI32::new(0));
        let recipe = Arc::new(AtomicI32::new(0));
        let (waits, checks, builds) = (up.clone(), network.clone(), recipe.clone());
        let model = Model::new("6.0.4", resources, move |model, exec| {
            if waits_for_up(&exec.argv) && !said_it_runs(model, exec) {
                return offline();
            }
            let ran = match () {
                () if waits_for_up(&exec.argv) => &waits,
                () if exec.instance == CHECKER => &checks,
                () => &builds,
            };
            let status = ran.load(Ordering::Relaxed);
            let stderr = if status == 0 { Vec::new() } else { b"E: it broke\n".to_vec() };
            Program::Exits { status, stdout: b"working\n".to_vec(), stderr }
        });
        let standin = Standin::model(name, &model).unwrap();
        Server { model, standin, up, network, recipe, free: FREE, memory: MEMORY }
    }

    /// Prepares the host as a service that just started does: how it ended, and each readiness
    /// said on the way, once in a row.
    fn prepare(&self) -> (Cloud, Vec<Readiness>) {
        let free = self.free;
        self.prepare_with(&move || Ok(free))
    }

    fn prepare_with(&self, free_disk: &dyn Fn() -> io::Result<u64>) -> (Cloud, Vec<Readiness>) {
        let said = Mutex::new(Vec::new());
        let memory = self.memory;
        let incus = Incus { socket: &self.standin.socket, free_disk, memory: &move || Ok(memory) };
        let say = |now: &Cloud| said.lock().push(now.readiness.clone());
        let ended = prepare::prepare(&incus, started(), &say);
        let mut said = said.into_inner();
        said.dedup();
        (ended, said)
    }

    /// The requests that changed something, from the `from`th on: method and target.
    fn changes_from(&self, from: usize) -> Vec<String> {
        let changed = self.standin.changes().into_iter().filter(|request| request.method != "GET");
        changed.skip(from).map(|request| format!("{} {}", request.method, request.target)).collect()
    }

    fn client(&self, project: &str) -> Client {
        Client::new(&self.standin.socket, project)
    }
}

/// Cloud on a host whose service just started.
fn started() -> Cloud {
    Cloud { incus: None, pool: None, readiness: preparing(&[], None) }
}

fn preparing(done: &[Step], step: Option<Step>) -> Readiness {
    Readiness::Preparing { done: done.to_vec(), step }
}

/// Not ready, as `reason` says, after the steps `done`, failed at `failed`.
fn failed(reason: Unready, done: &[Step], failed: Option<Step>) -> Readiness {
    Readiness::NotReady { reason, done: done.to_vec(), failed }
}

/// Not ready, as `reason` says, before any step.
fn not_ready(reason: Unready) -> Readiness {
    failed(reason, &[], None)
}

/// What giving the new container at `instance` the unit that says its system runs asks of Incus:
/// the unit, its drop-in's folder and the drop-in.
fn ready_unit(instance: &str) -> [String; 3] {
    let files = format!("POST {instance}/files?project=koyo-environments&path=%2Fetc%2Fsystemd%2Fsystem%2F");
    [
        format!("{files}koyo-ready.service"),
        format!("{files}multi-user.target.d"),
        format!("{files}multi-user.target.d%2Fkoyo.conf"),
    ]
}

/// What making the network check's container, waiting for it to be up, checking and removing it
/// asks of Incus.
fn checked() -> Vec<String> {
    let instances = "/1.0/instances?project=koyo-environments";
    let checker = "/1.0/instances/network-check";
    let mut asked = vec![format!("POST {instances}")];
    asked.extend(ready_unit(checker));
    asked.extend([
        format!("PUT {checker}/state?project=koyo-environments"),
        format!("POST {checker}/exec?project=koyo-environments"),
        format!("POST {checker}/exec?project=koyo-environments"),
        format!("PUT {checker}/state?project=koyo-environments"),
        format!("DELETE {checker}?project=koyo-environments"),
    ]);
    asked
}

#[test]
fn koyo_s_objects_are_made_once_then_reused_and_the_person_s_are_left_alone() {
    let server = Server::new("cloud-objects", SERVER);
    server.model.add_pool("default", "btrfs", 260 * GIB, 0);
    server.model.add_network("incusbr0", settings(&[("ipv4.nat", "true")]));
    let theirs = Container {
        status: "Running".to_owned(),
        profiles: vec!["default".to_owned()],
        config: Config::new(),
        devices: Devices::new(),
        source: json!({ "type": "image", "alias": "debian/13" }),
        last_used_at: None,
        snapshots: Vec::new(),
    };
    server.model.add_instance("default", "theirs", theirs.clone());

    let (ended, said) = server.prepare();
    let pool = Pool { size: FREE - 20 * GB, free: FREE - 20 * GB };
    let incus = Some("6.0.4".to_owned());
    let ready = Cloud { incus, pool: Some(pool), readiness: Readiness::Ready };
    assert_eq!(ended, ready);
    let storage = Step::Storage { size: FREE - 20 * GB, left: 20 * GB };
    let (network, base) = (Step::Network, Step::Base);
    let steps = [
        preparing(&[], None),
        preparing(&[], Some(storage)),
        preparing(&[storage], None),
        preparing(&[storage], Some(network)),
        preparing(&[storage, network], None),
        preparing(&[storage, network], Some(base)),
        preparing(&[storage, network, base], None),
    ];
    assert_eq!(said, steps);
    let base = format!("/1.0/instances/{}", base::name());
    let mut made = vec![
        "POST /1.0/storage-pools".to_owned(),
        "POST /1.0/networks?project=default".to_owned(),
        "POST /1.0/projects".to_owned(),
        "POST /1.0/profiles?project=koyo".to_owned(),
        "POST /1.0/projects".to_owned(),
        "POST /1.0/profiles?project=koyo-environments".to_owned(),
    ];
    made.extend(checked());
    made.push("POST /1.0/instances?project=koyo-environments".to_owned());
    made.extend(ready_unit(&base));
    made.extend([
        format!("PUT {base}/state?project=koyo-environments"),
        format!("POST {base}/exec?project=koyo-environments"),
        format!("POST {base}/exec?project=koyo-environments"),
        format!("PUT {base}/state?project=koyo-environments"),
        format!("POST {base}/snapshots?project=koyo-environments"),
    ]);
    assert_eq!(server.changes_from(0), made);
    let features = settings(&[
        ("features.images", "true"),
        ("features.networks", "false"),
        ("features.profiles", "true"),
    ]);
    for project in [WORKTREES, ENVIRONMENTS] {
        assert_eq!(server.model.project(project), Some(features.clone()));
    }
    let bridge = settings(&[
        ("ipv4.address", "auto"),
        ("ipv4.nat", "true"),
        ("ipv6.address", "auto"),
        ("ipv6.nat", "true"),
    ]);
    assert_eq!(server.model.network(objects::BRIDGE), Some(bridge));

    let (again, said) = server.prepare();
    assert_eq!(again, ready);
    let checked_alone =
        [preparing(&[], None), preparing(&[], Some(network)), preparing(&[network], None)];
    assert_eq!(said, checked_alone);
    assert_eq!(server.changes_from(made.len()), checked());
    assert_eq!(server.model.instances("default"), [("theirs".to_owned(), theirs)].into());
    let size = settings(&[("size", &(260 * GIB).to_string())]);
    assert_eq!(server.model.pool("default"), Some(("btrfs".to_owned(), size)));
    assert_eq!(server.model.profile("default", "default"), Some((Config::new(), Devices::new())));
}

#[test]
fn the_profile_gives_containers_every_core_but_the_first_and_the_memory_but_3_gib() {
    let server = Server::new("cloud-profile", SERVER);
    assert_eq!(server.prepare().0.readiness, Readiness::Ready);
    let config = settings(&[
        ("limits.cpu", "1-7"),
        ("limits.memory", "21985280000"),
        ("limits.memory.enforce", "hard"),
        ("security.nesting", "true"),
        ("security.syscalls.intercept.mknod", "true"),
        ("security.syscalls.intercept.setxattr", "true"),
    ]);
    let devices = Devices::from([
        ("root".to_owned(), settings(&[("type", "disk"), ("path", "/"), ("pool", "koyo")])),
        ("eth0".to_owned(), settings(&[
            ("type", "nic"),
            ("name", "eth0"),
            ("network", "koyobr0"),
            ("security.port_isolation", "true"),
        ])),
    ]);
    for project in [WORKTREES, ENVIRONMENTS] {
        assert_eq!(server.model.profile(project, "koyo"), Some((config.clone(), devices.clone())));
    }
    let profile = objects::profile;
    let mut one_core = config;
    one_core.remove("limits.cpu");
    one_core.insert("limits.memory".to_owned(), GIB.to_string());
    assert_eq!(profile(1, 4 * GIB).unwrap().config, one_core);
    assert_eq!(profile(2, 8 * GIB).unwrap().config["limits.cpu"], "1-1");
    assert_eq!(profile(4, 3 * GIB), Err(Unready::NoMemory { total: 3 * GIB, keeps: 3 * GIB }));
}

#[test]
fn the_profile_follows_the_machine_it_s_on_now() {
    let server = Server::new("cloud-profile-machine", SERVER);
    let from_incus = settings(&[
        ("limits.cpu", "1-7"),
        ("limits.memory", "22548578304"),
        ("limits.memory.enforce", "hard"),
    ]);
    let devices = objects::profile(SERVER.cores, MEMORY).unwrap().devices;
    for project in [WORKTREES, ENVIRONMENTS] {
        let client = server.client(project);
        client.ensure_project(&settings(&[("features.profiles", "true")])).unwrap();
        client.put_profile("koyo", &from_incus, &devices).unwrap();
    }
    assert_eq!(server.prepare().0.readiness, Readiness::Ready);
    for project in [WORKTREES, ENVIRONMENTS] {
        let (config, _) = server.model.profile(project, "koyo").unwrap();
        assert_eq!(config["limits.memory"], "21985280000");
    }

    let mut one_core = Server::new("cloud-profile-one-core", Resources { cores: 1 });
    one_core.memory = 4 * GIB;
    let stale = objects::profile(SERVER.cores, MEMORY).unwrap();
    for project in [WORKTREES, ENVIRONMENTS] {
        let client = one_core.client(project);
        client.ensure_project(&settings(&[("features.profiles", "true")])).unwrap();
        client.put_profile("koyo", &stale.config, &stale.devices).unwrap();
    }
    assert_eq!(one_core.prepare().0.readiness, Readiness::Ready);
    let now = settings(&[
        ("limits.memory", &GIB.to_string()),
        ("limits.memory.enforce", "hard"),
        ("security.nesting", "true"),
        ("security.syscalls.intercept.mknod", "true"),
        ("security.syscalls.intercept.setxattr", "true"),
    ]);
    for project in [WORKTREES, ENVIRONMENTS] {
        assert_eq!(one_core.model.profile(project, "koyo").unwrap().0, now);
    }

    let mut small = Server::new("cloud-profile-small", Resources { cores: 2 });
    small.memory = 3 * GIB;
    let (ended, _) = small.prepare();
    assert_eq!(ended.readiness, not_ready(Unready::NoMemory { total: 3 * GIB, keeps: 3 * GIB }));
    assert_eq!(small.changes_from(0), Vec::<String>::new());
}

#[test]
fn the_kernel_s_memory_is_its_mem_total() {
    let scratch = Scratch::take("cloud-meminfo").unwrap();
    let meminfo = scratch.folder().join("meminfo");
    let said = "MemTotal:       24615728 kB\nMemFree:        19453844 kB\nMemAvailable:   23504412 kB\n";
    std::fs::write(&meminfo, said).unwrap();
    assert_eq!(super::memory(&meminfo).unwrap(), MEMORY);
}

#[test]
fn the_pool_is_the_free_disk_less_20_gb_made_once() {
    let server = Server::new("cloud-pool", SERVER);
    server.prepare();
    let size = (FREE - 20 * GB).to_string();
    assert_eq!(server.model.pool("koyo"), Some(("btrfs".to_owned(), settings(&[("size", &size)]))));
    let (again, said) = server.prepare_with(&|| Err(io::Error::other("not asked")));
    assert_eq!(again.readiness, Readiness::Ready);
    let stored = |readiness: &Readiness| match readiness {
        Readiness::Preparing { done, step } => {
            done.iter().chain(step).any(|step| matches!(step, Step::Storage { .. }))
        }
        Readiness::Ready | Readiness::NotReady { .. } => false,
    };
    assert!(!said.iter().any(stored));

    let mut small = Server::new("cloud-pool-small", SERVER);
    small.free = 15 * GB;
    let (ended, said) = small.prepare();
    assert_eq!(ended.readiness, not_ready(Unready::NoSpace { free: 15 * GB, keeps: 20 * GB }));
    assert_eq!(said, [preparing(&[], None)]);
    assert_eq!(small.model.pool("koyo"), None);
    assert_eq!(small.changes_from(0), Vec::<String>::new());
}

#[test]
fn the_network_check_says_what_containers_lack_and_leaves_none_behind() {
    let server = Server::new("cloud-network", SERVER);
    server.model.add_instance(ENVIRONMENTS, CHECKER, Container {
        status: "Running".to_owned(),
        profiles: vec!["koyo".to_owned()],
        config: Config::new(),
        devices: Devices::new(),
        source: json!(null),
        last_used_at: None,
        snapshots: Vec::new(),
    });
    let storage = Step::Storage { size: FREE - 20 * GB, left: 20 * GB };
    for (up, network, check, made) in [
        (3, 0, Check::Address, &[storage][..]),
        (0, 4, Check::Name, &[]),
        (0, 5, Check::Https, &[]),
    ] {
        server.up.store(up, Ordering::Relaxed);
        server.network.store(network, Ordering::Relaxed);
        let (ended, said) = server.prepare();
        let cut_off = Unready::NoNetwork { bridge: "koyobr0".to_owned(), failed: check };
        assert_eq!(ended.readiness, failed(cut_off, made, Some(Step::Network)));
        assert_eq!(said.last(), Some(&preparing(made, Some(Step::Network))));
        assert_eq!(server.model.instances(ENVIRONMENTS), BTreeMap::new());
    }
    server.network.store(7, Ordering::Relaxed);
    let detail = "The network check exited with 7: E: it broke".to_owned();
    let broke = failed(Unready::Failed { detail }, &[], Some(Step::Network));
    assert_eq!(server.prepare().0.readiness, broke);
    server.up.store(2, Ordering::Relaxed);
    let detail = "The network check couldn't run. The container's system didn't finish starting: \
                  E: it broke"
        .to_owned();
    let unstarted = failed(Unready::Failed { detail }, &[], Some(Step::Network));
    assert_eq!(server.prepare().0.readiness, unstarted);

    let execs = server.standin.execs();
    assert!(waits_for_up(&execs[0].argv), "the check ran before its container was up");
    for ran in execs.windows(2).filter(|ran| !waits_for_up(&ran[1].argv)) {
        assert!(waits_for_up(&ran[0].argv), "the check ran before its container was up");
        assert_eq!(ran[1].argv[..2], ["sh", "-c"]);
        assert!(ran[1].argv[2].contains("https://deb.debian.org/"));
    }
    assert!(execs.iter().all(|exec| (exec.user, exec.group) == (0, 0)));

    server.up.store(0, Ordering::Relaxed);
    server.network.store(0, Ordering::Relaxed);
    assert_eq!(server.prepare().0.readiness, Readiness::Ready);
    assert_eq!(server.model.instances(ENVIRONMENTS).keys().collect::<Vec<_>>(), [&base::name()]);
}

#[test]
fn the_base_is_built_from_debian_once_and_found_again() {
    let server = Server::new("cloud-base", SERVER);
    server.recipe.store(100, Ordering::Relaxed);
    let detail = "The base image's recipe exited with 100: E: it broke".to_owned();
    let (broke, said) = server.prepare();
    let storage = Step::Storage { size: FREE - 20 * GB, left: 20 * GB };
    let checked = [storage, Step::Network];
    assert_eq!(broke.readiness, failed(Unready::Failed { detail }, &checked, Some(Step::Base)));
    assert_eq!(said.last(), Some(&preparing(&checked, Some(Step::Base))));
    assert_eq!(server.model.instances(ENVIRONMENTS), BTreeMap::new());

    server.recipe.store(0, Ordering::Relaxed);
    assert_eq!(server.prepare().0.readiness, Readiness::Ready);
    let name = base::name();
    assert!(name.starts_with("base-") && name.len() == 17, "{name}");
    let built = &server.model.instances(ENVIRONMENTS)[&name];
    assert_eq!(built.status, "Stopped");
    assert_eq!(snapshots(built), ["ready"]);
    assert_eq!(built.profiles, ["koyo"]);
    let debian = json!({
        "type": "image",
        "server": "https://images.linuxcontainers.org",
        "protocol": "simplestreams",
        "alias": "debian/13",
    });
    assert_eq!(built.source, debian);

    let exec = format!("/1.0/instances/{name}/exec");
    let execs = || server.standin.changes().iter().filter(|request| request.path() == exec).count();
    let before = execs();
    let (again, said) = server.prepare();
    assert_eq!(again.readiness, Readiness::Ready);
    let network = Step::Network;
    let checked_alone =
        [preparing(&[], None), preparing(&[], Some(network)), preparing(&[network], None)];
    assert_eq!(said, checked_alone);
    assert_eq!(execs(), before);
}

#[test]
fn a_base_an_earlier_build_left_without_its_snapshot_is_built_again() {
    let server = Server::new("cloud-base-left", SERVER);
    server.model.add_instance(ENVIRONMENTS, &base::name(), Container {
        status: "Running".to_owned(),
        profiles: vec!["koyo".to_owned()],
        config: Config::new(),
        devices: Devices::new(),
        source: json!(null),
        last_used_at: None,
        snapshots: Vec::new(),
    });
    let (ended, said) = server.prepare();
    assert_eq!(ended.readiness, Readiness::Ready);
    let storage = Step::Storage { size: FREE - 20 * GB, left: 20 * GB };
    let built = [storage, Step::Network, Step::Base];
    let base = [preparing(&built[..2], Some(Step::Base)), preparing(&built, None)];
    assert_eq!(said[said.len() - 2..], base);
    assert_eq!(snapshots(&server.model.instances(ENVIRONMENTS)[&base::name()]), ["ready"]);
}

#[test]
fn incus_out_of_reach_says_why() {
    let scratch = Scratch::take("unreached").unwrap();
    let folder = scratch.folder();
    let prepare = |socket: &Path| {
        let incus = Incus { socket, free_disk: &|| Ok(FREE), memory: &|| Ok(MEMORY) };
        prepare::prepare(&incus, started(), &|_| {})
    };
    let missing = prepare(&folder.join("missing.sock"));
    assert_eq!((missing.incus, missing.readiness), (None, not_ready(Unready::NoIncus)));

    let stopped = folder.join("stopped.sock");
    drop(UnixListener::bind(&stopped).unwrap());
    assert_eq!(prepare(&stopped).readiness, not_ready(Unready::NoIncus));

    let refused = folder.join("refused.sock");
    let _listening = UnixListener::bind(&refused).unwrap();
    std::fs::set_permissions(&refused, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(prepare(&refused).readiness, not_ready(Unready::NotAllowed));
}
