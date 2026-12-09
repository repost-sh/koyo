//! Incus's objects, kept as Incus keeps them, for a stand-in to answer
//! ([`Standin::model`](super::Standin::model)): storage pools and networks, the server's own;
//! projects, each with its profiles and instances, and instances' snapshots. It answers what it
//! holds, refuses what Incus refuses (a name taken, a project or profile that isn't there,
//! deleting a running instance, an exec in a stopped one), and runs each exec as the test's
//! programs say, or for real here ([`Model::here`]). What isn't there it refuses with the code
//! and words Incus 6.0.4 gives, as a server answered them: a pool's read with 404, its space's
//! with 500. It starts as Incus does, with the project `default` and its profile `default`.
//! What it does to instances is `instances`'.

mod instances;

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use serde_json::{Value, json};

use super::{Exec, Program, Reply, Request, Shared};
use crate::{Config, Devices, Resources};

type Programs = Box<dyn Fn(&Exec) -> Program + Send + Sync>;
type Answers = Box<dyn Fn(&Exec) -> Option<Program> + Send + Sync>;

/// A stand-in Incus's objects, as a stand-in serving it answers them.
pub struct Model {
    version: String,
    resources: Resources,
    objects: Mutex<Objects>,
    runs: Runs,
    /// The stand-ins serving it, whose execs in an instance end as it stops.
    standins: Mutex<Vec<Weak<Shared>>>,
}

/// What its instances' execs run, and where their files are.
enum Runs {
    /// What the test's programs say; their files aren't kept.
    Programs(Programs),
    /// This machine's processes and files, exactly as asked for (`here`), but for the execs the
    /// test's answers answer.
    Here(Answers),
}

#[derive(Default)]
struct Objects {
    pools: BTreeMap<String, Pool>,
    networks: BTreeMap<String, Config>,
    /// Each project's configuration, by name.
    projects: BTreeMap<String, Config>,
    /// Each profile's configuration and devices, by its project and name.
    profiles: BTreeMap<(String, String), (Config, Devices)>,
    /// Each instance, by its project and name.
    instances: BTreeMap<(String, String), Container>,
}

struct Pool {
    driver: String,
    config: Config,
    used: u64,
}

/// A container the model holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    /// "Running" or "Stopped".
    pub status: String,
    pub profiles: Vec<String>,
    /// Its own configuration, its volatile keys among it.
    pub config: Config,
    /// Its own devices, by name.
    pub devices: Devices,
    /// What it was made from, as its request said.
    pub source: Value,
    /// When it last started, in RFC 3339: none until it has.
    pub last_used_at: Option<String>,
    /// Its snapshots, in the order they were taken.
    pub snapshots: Vec<Snapshot>,
}

/// A snapshot the model holds: its instance's configuration and devices as they were when it was
/// taken, which a copy of it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub name: String,
    pub config: Config,
    pub devices: Devices,
}

fn succeeded() -> Reply {
    Reply::Operation(json!({
        "status": "Success", "status_code": 200, "err": "", "metadata": null,
    }))
}

fn done() -> Reply {
    Reply::Sync(json!({}))
}

fn not_found() -> Reply {
    Reply::Error(404, "not found".to_owned())
}

impl Model {
    /// Incus `version` on a machine of `resources`, each of its execs running what `programs`
    /// says, its files API not kept.
    pub fn new(
        version: &str,
        resources: Resources,
        programs: impl Fn(&Exec) -> Program + Send + Sync + 'static,
    ) -> Arc<Model> {
        Model::running(version, resources, Runs::Programs(Box::new(programs)))
    }

    /// Incus `version` on a machine of `resources`, whose every instance runs its execs for real
    /// on this machine, and acts on this machine's files whether it runs or not, exactly as they
    /// are asked for, as [`Standin::here`](super::Standin::here)'s do.
    pub fn here(version: &str, resources: Resources) -> Arc<Model> {
        Model::here_answering(version, resources, |_| None)
    }

    /// As [`here`](Model::here), but for the execs `answers` answers with a program: what this
    /// machine can't run as a container would, as what waits for a container's own boot.
    pub fn here_answering(
        version: &str,
        resources: Resources,
        answers: impl Fn(&Exec) -> Option<Program> + Send + Sync + 'static,
    ) -> Arc<Model> {
        Model::running(version, resources, Runs::Here(Box::new(answers)))
    }

    fn running(version: &str, resources: Resources, runs: Runs) -> Arc<Model> {
        let mut objects = Objects::default();
        objects.projects.insert("default".to_owned(), Config::new());
        let default = ("default".to_owned(), "default".to_owned());
        objects.profiles.insert(default, (Config::new(), Devices::new()));
        Arc::new(Model {
            version: version.to_owned(),
            resources,
            objects: Mutex::new(objects),
            runs,
            standins: Mutex::new(Vec::new()),
        })
    }

    /// Gives it the stand-in `shared` that serves it, whose execs it ends.
    pub(super) fn serve(&self, shared: &Arc<Shared>) {
        self.standins.lock().push(Arc::downgrade(shared));
    }

    /// Ends the execs in `project`'s instance `name` that are running in its stand-ins.
    fn end_execs(&self, project: &str, name: &str) {
        for standin in self.standins.lock().iter().filter_map(Weak::upgrade) {
            standin.execs.end(&standin, project, name);
        }
    }

    /// Gives it the pool `name`, of `driver`, of `size` bytes, `used` of them used.
    pub fn add_pool(&self, name: &str, driver: &str, size: u64, used: u64) {
        let config = Config::from([("size".to_owned(), size.to_string())]);
        let pool = Pool {
            driver: driver.to_owned(),
            config,
            used,
        };
        self.objects.lock().pools.insert(name.to_owned(), pool);
    }

    /// Gives it the network `name`, with `config`.
    pub fn add_network(&self, name: &str, config: Config) {
        self.objects.lock().networks.insert(name.to_owned(), config);
    }

    /// Gives `project` the profile `name`.
    pub fn add_profile(&self, project: &str, name: &str, config: Config, devices: Devices) {
        let key = (project.to_owned(), name.to_owned());
        self.objects.lock().profiles.insert(key, (config, devices));
    }

    /// Gives `project` the instance `name`.
    pub fn add_instance(&self, project: &str, name: &str, instance: Container) {
        let key = (project.to_owned(), name.to_owned());
        self.objects.lock().instances.insert(key, instance);
    }

    /// The pool `name`'s driver and configuration.
    pub fn pool(&self, name: &str) -> Option<(String, Config)> {
        let objects = self.objects.lock();
        let pool = objects.pools.get(name)?;
        Some((pool.driver.clone(), pool.config.clone()))
    }

    pub fn network(&self, name: &str) -> Option<Config> {
        self.objects.lock().networks.get(name).cloned()
    }

    pub fn project(&self, name: &str) -> Option<Config> {
        self.objects.lock().projects.get(name).cloned()
    }

    pub fn profile(&self, project: &str, name: &str) -> Option<(Config, Devices)> {
        let key = (project.to_owned(), name.to_owned());
        self.objects.lock().profiles.get(&key).cloned()
    }

    /// `project`'s instances, by name.
    pub fn instances(&self, project: &str) -> BTreeMap<String, Container> {
        let objects = self.objects.lock();
        (objects.instances.iter())
            .filter(|((owner, _), _)| owner == project)
            .map(|((_, name), instance)| (name.clone(), instance.clone()))
            .collect()
    }

    /// What it answers `request`.
    pub(super) fn answer(&self, request: &Request) -> Reply {
        let path = request.path().to_owned();
        let segments: Vec<&str> = path.trim_start_matches("/1.0").split('/').skip(1).collect();
        let project = request.project();
        let method = request.method.as_str();
        match (method, segments.as_slice()) {
            ("GET", []) => Reply::Sync(json!({
                "api_version": "1.0", "auth": "trusted",
                "environment": { "server_version": self.version },
            })),
            ("GET", ["resources"]) => Reply::Sync(json!({
                "cpu": { "architecture": "x86_64", "total": self.resources.cores },
            })),
            (_, ["storage-pools", rest @ ..]) => self.pools(method, rest, request),
            (_, ["networks", rest @ ..]) => self.networks(method, rest, request),
            (_, ["projects", rest @ ..]) => self.projects(method, rest, request),
            (_, ["profiles", rest @ ..]) => self.profiles(method, rest, &project, request),
            (_, ["instances", rest @ ..]) => self.instance(method, rest, &project, request),
            _ => not_found(),
        }
    }

    fn pools(&self, method: &str, rest: &[&str], request: &Request) -> Reply {
        let mut objects = self.objects.lock();
        match (method, rest) {
            ("POST", []) => {
                let body = request.json();
                let name = body["name"].as_str().unwrap_or_default().to_owned();
                if objects.pools.contains_key(&name) {
                    return Reply::Error(409, "Storage pool already exists".to_owned());
                }
                let pool = Pool {
                    driver: body["driver"].as_str().unwrap_or_default().to_owned(),
                    config: serde_json::from_value(body["config"].clone()).unwrap_or_default(),
                    used: 0,
                };
                objects.pools.insert(name, pool);
                Reply::Sync(Value::Null)
            }
            ("GET", [name]) => match objects.pools.get(*name) {
                Some(pool) => Reply::Sync(json!({
                    "name": name, "driver": pool.driver, "config": pool.config,
                    "status": "Created", "used_by": [], "locations": ["none"], "description": "",
                })),
                None => Reply::Error(404, "Storage pool not found".to_owned()),
            },
            ("GET", [name, "resources"]) => match objects.pools.get(*name) {
                Some(pool) => {
                    let size = pool.config.get("size").and_then(|size| size.parse().ok());
                    let total: u64 = size.unwrap_or(0);
                    Reply::Sync(json!({ "space": { "used": pool.used, "total": total } }))
                }
                None => Reply::Error(500, "Storage pool not found".to_owned()),
            },
            _ => not_found(),
        }
    }

    fn networks(&self, method: &str, rest: &[&str], request: &Request) -> Reply {
        let mut objects = self.objects.lock();
        match (method, rest) {
            ("POST", []) => {
                let body = request.json();
                let name = body["name"].as_str().unwrap_or_default().to_owned();
                if objects.networks.contains_key(&name) {
                    return Reply::Error(409, "The network already exists".to_owned());
                }
                let config = serde_json::from_value(body["config"].clone()).unwrap_or_default();
                objects.networks.insert(name, config);
                Reply::Sync(Value::Null)
            }
            ("GET", [name]) => match objects.networks.get(*name) {
                Some(config) => Reply::Tagged(
                    json!({
                        "name": name, "type": "bridge", "managed": true, "status": "Created",
                        "config": config, "used_by": [], "project": "default",
                    }),
                    "n1".to_owned(),
                ),
                None => Reply::Error(404, "Network not found".to_owned()),
            },
            _ => not_found(),
        }
    }

    fn projects(&self, method: &str, rest: &[&str], request: &Request) -> Reply {
        let mut objects = self.objects.lock();
        let body = request.json();
        let config: Config = serde_json::from_value(body["config"].clone()).unwrap_or_default();
        match (method, rest) {
            ("POST", []) => {
                let name = body["name"].as_str().unwrap_or_default().to_owned();
                if objects.projects.contains_key(&name) {
                    return Reply::Error(409, "Project already exists".to_owned());
                }
                if config.get("features.profiles").is_some_and(|on| on == "true") {
                    let default = (name.clone(), "default".to_owned());
                    objects.profiles.insert(default, (Config::new(), Devices::new()));
                }
                objects.projects.insert(name, config);
                Reply::Sync(Value::Null)
            }
            ("GET", [name]) => match objects.projects.get(*name) {
                Some(config) => {
                    Reply::Tagged(json!({ "name": name, "config": config }), "p1".to_owned())
                }
                None => Reply::Error(404, "Project not found".to_owned()),
            },
            ("PATCH", [name]) => match objects.projects.get_mut(*name) {
                Some(kept) => {
                    kept.extend(config);
                    done()
                }
                None => Reply::Error(404, "Project not found".to_owned()),
            },
            _ => not_found(),
        }
    }

    fn profiles(&self, method: &str, rest: &[&str], project: &str, request: &Request) -> Reply {
        let mut objects = self.objects.lock();
        if !objects.projects.contains_key(project) {
            let missing = format!("Failed loading project \"{project}\": Project not found");
            return Reply::Error(404, missing);
        }
        let body = request.json();
        let config: Config = serde_json::from_value(body["config"].clone()).unwrap_or_default();
        let devices: Devices = serde_json::from_value(body["devices"].clone()).unwrap_or_default();
        let key = |name: &str| (project.to_owned(), name.to_owned());
        match (method, rest) {
            ("POST", []) => {
                let profile = key(body["name"].as_str().unwrap_or_default());
                if objects.profiles.contains_key(&profile) {
                    return Reply::Error(409, "Profile already exists".to_owned());
                }
                objects.profiles.insert(profile, (config, devices));
                Reply::Sync(Value::Null)
            }
            ("GET", [name]) => match objects.profiles.get(&key(name)) {
                Some((config, devices)) => Reply::Tagged(
                    json!({
                        "name": name, "config": config, "devices": devices, "project": project,
                    }),
                    "f1".to_owned(),
                ),
                None => Reply::Error(404, "Fetch profile: Profile not found".to_owned()),
            },
            ("PUT", [name]) => match objects.profiles.get_mut(&key(name)) {
                Some(kept) => {
                    *kept = (config, devices);
                    done()
                }
                None => Reply::Error(404, "Profile not found".to_owned()),
            },
            _ => not_found(),
        }
    }
}
