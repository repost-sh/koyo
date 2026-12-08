//! A route that keeps what it's asked to make, as Incus keeps it: storage pools and networks,
//! the server's own; projects, each with its profiles and instances, and instances' snapshots.
//! It answers what it holds, refuses what Incus refuses (a name taken, a project or profile
//! that isn't there, deleting a running instance, an exec in a stopped one), and runs each exec
//! as the test's programs say. It starts as Incus does, with the project `default` and its
//! profile `default`.

use std::collections::BTreeMap;
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};

use super::{Exec, Program, Reply, Request};
use crate::{Config, Devices, Resources};

type Programs = Box<dyn Fn(&Exec) -> Program + Send + Sync>;

/// A stand-in Incus's objects, as a route answers them ([`Model::route`]).
pub struct Model {
    version: String,
    resources: Resources,
    objects: Mutex<Objects>,
    programs: Programs,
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
    pub config: Config,
    /// What it was made from, as its request said.
    pub source: Value,
    /// Its snapshots' names, in the order they were taken.
    pub snapshots: Vec<String>,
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
    Reply::Error(404, "not found")
}

impl Model {
    /// Incus `version` on a machine of `resources`, each of its execs running what `programs`
    /// says.
    pub fn new(
        version: &str,
        resources: Resources,
        programs: impl Fn(&Exec) -> Program + Send + Sync + 'static,
    ) -> Arc<Model> {
        let mut objects = Objects::default();
        objects.projects.insert("default".to_owned(), Config::new());
        let default = ("default".to_owned(), "default".to_owned());
        objects.profiles.insert(default, (Config::new(), Devices::new()));
        Arc::new(Model {
            version: version.to_owned(),
            resources,
            objects: Mutex::new(objects),
            programs: Box::new(programs),
        })
    }

    /// The route that answers as the model holds.
    pub fn route(self: &Arc<Self>) -> impl Fn(&Request) -> Reply + Send + Sync + 'static {
        let model = Arc::clone(self);
        move |request| model.answer(request)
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

    fn answer(&self, request: &Request) -> Reply {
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
                "memory": { "used": 0, "total": self.resources.memory },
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
                    return Reply::Error(409, "Storage pool already exists");
                }
                let pool = Pool {
                    driver: body["driver"].as_str().unwrap_or_default().to_owned(),
                    config: serde_json::from_value(body["config"].clone()).unwrap_or_default(),
                    used: 0,
                };
                objects.pools.insert(name, pool);
                Reply::Sync(Value::Null)
            }
            ("GET", [name, "resources"]) => match objects.pools.get(*name) {
                Some(pool) => {
                    let size = pool.config.get("size").and_then(|size| size.parse().ok());
                    let total: u64 = size.unwrap_or(0);
                    Reply::Sync(json!({ "space": { "used": pool.used, "total": total } }))
                }
                None => Reply::Error(404, "Storage pool not found"),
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
                    return Reply::Error(409, "The network already exists");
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
                    "n1",
                ),
                None => Reply::Error(404, "Network not found"),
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
                    return Reply::Error(409, "Project already exists");
                }
                if config.get("features.profiles").is_some_and(|on| on == "true") {
                    let default = (name.clone(), "default".to_owned());
                    objects.profiles.insert(default, (Config::new(), Devices::new()));
                }
                objects.projects.insert(name, config);
                Reply::Sync(Value::Null)
            }
            ("GET", [name]) => match objects.projects.get(*name) {
                Some(config) => Reply::Tagged(json!({ "name": name, "config": config }), "p1"),
                None => Reply::Error(404, "Project not found"),
            },
            ("PATCH", [name]) => match objects.projects.get_mut(*name) {
                Some(kept) => {
                    kept.extend(config);
                    done()
                }
                None => Reply::Error(404, "Project not found"),
            },
            _ => not_found(),
        }
    }

    fn profiles(&self, method: &str, rest: &[&str], project: &str, request: &Request) -> Reply {
        let mut objects = self.objects.lock();
        if !objects.projects.contains_key(project) {
            return Reply::Error(404, "Project not found");
        }
        let body = request.json();
        let config: Config = serde_json::from_value(body["config"].clone()).unwrap_or_default();
        let devices: Devices = serde_json::from_value(body["devices"].clone()).unwrap_or_default();
        let key = |name: &str| (project.to_owned(), name.to_owned());
        match (method, rest) {
            ("POST", []) => {
                let profile = key(body["name"].as_str().unwrap_or_default());
                if objects.profiles.contains_key(&profile) {
                    return Reply::Error(409, "Profile already exists");
                }
                objects.profiles.insert(profile, (config, devices));
                Reply::Sync(Value::Null)
            }
            ("GET", [name]) => match objects.profiles.get(&key(name)) {
                Some((config, devices)) => Reply::Tagged(
                    json!({
                        "name": name, "config": config, "devices": devices, "project": project,
                    }),
                    "f1",
                ),
                None => Reply::Error(404, "Profile not found"),
            },
            ("PUT", [name]) => match objects.profiles.get_mut(&key(name)) {
                Some(kept) => {
                    *kept = (config, devices);
                    done()
                }
                None => Reply::Error(404, "Profile not found"),
            },
            _ => not_found(),
        }
    }

    fn instance(&self, method: &str, rest: &[&str], project: &str, request: &Request) -> Reply {
        let mut objects = self.objects.lock();
        if !objects.projects.contains_key(project) {
            return Reply::Error(404, "Project not found");
        }
        let body = request.json();
        let key = |name: &str| (project.to_owned(), name.to_owned());
        match (method, rest) {
            ("POST", []) => {
                let name = body["name"].as_str().unwrap_or_default();
                if objects.instances.contains_key(&key(name)) {
                    return Reply::Error(409, "Instance already exists");
                }
                let profiles: Vec<String> =
                    serde_json::from_value(body["profiles"].clone()).unwrap_or_default();
                let missing = (profiles.iter())
                    .any(|profile| !objects.profiles.contains_key(&key(profile)));
                if missing {
                    return Reply::Error(400, "Requested profile doesn't exist");
                }
                let instance = Container {
                    status: "Stopped".to_owned(),
                    profiles,
                    config: serde_json::from_value(body["config"].clone()).unwrap_or_default(),
                    source: body["source"].clone(),
                    snapshots: Vec::new(),
                };
                objects.instances.insert(key(name), instance);
                succeeded()
            }
            ("GET", []) => {
                let listed: Vec<Value> = (objects.instances.iter())
                    .filter(|((owner, _), _)| owner == project)
                    .map(|((_, name), instance)| rendered(name, instance))
                    .collect();
                Reply::Sync(Value::Array(listed))
            }
            ("GET", [name]) => match objects.instances.get(&key(name)) {
                Some(instance) => Reply::Tagged(rendered(name, instance), "i1"),
                None => Reply::Error(404, "Instance not found"),
            },
            ("DELETE", [name]) => match objects.instances.get(&key(name)) {
                Some(instance) if instance.status == "Running" => {
                    Reply::Error(400, "Instance is running")
                }
                Some(_) => {
                    objects.instances.remove(&key(name));
                    succeeded()
                }
                None => Reply::Error(404, "Instance not found"),
            },
            ("PUT", [name, "state"]) => match objects.instances.get_mut(&key(name)) {
                Some(instance) => {
                    instance.status = match body["action"].as_str() {
                        Some("start") => "Running".to_owned(),
                        _ => "Stopped".to_owned(),
                    };
                    succeeded()
                }
                None => Reply::Error(404, "Instance not found"),
            },
            ("POST", [name, "snapshots"]) => match objects.instances.get_mut(&key(name)) {
                Some(instance) => {
                    let snapshot = body["name"].as_str().unwrap_or_default().to_owned();
                    instance.snapshots.push(snapshot);
                    succeeded()
                }
                None => Reply::Error(404, "Instance not found"),
            },
            ("GET", [name, "snapshots"]) => match objects.instances.get(&key(name)) {
                Some(instance) => {
                    let snapshots: Vec<Value> = (instance.snapshots.iter())
                        .map(|snapshot| {
                            json!({ "name": snapshot, "created_at": "2026-12-08T18:00:00Z" })
                        })
                        .collect();
                    Reply::Sync(Value::Array(snapshots))
                }
                None => Reply::Error(404, "Instance not found"),
            },
            ("POST", [name, "exec"]) => {
                let running = match objects.instances.get(&key(name)) {
                    Some(instance) => instance.status == "Running",
                    None => return Reply::Error(404, "Instance not found"),
                };
                drop(objects);
                match Exec::of(request) {
                    Some(exec) if running => Reply::Exec((self.programs)(&exec)),
                    Some(_) => Reply::Error(400, "Instance is not running"),
                    None => Reply::Error(400, "An exec that doesn't read"),
                }
            }
            _ => not_found(),
        }
    }
}

/// `instance`, named `name`, as Incus renders it with its state.
fn rendered(name: &str, instance: &Container) -> Value {
    json!({
        "name": name, "status": instance.status, "type": "container",
        "profiles": instance.profiles, "config": instance.config,
        "state": { "status": instance.status, "network": null },
    })
}
