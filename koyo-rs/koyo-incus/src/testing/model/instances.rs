//! The model's instances, as Incus 6.0.4 keeps them:
//!
//! - one is made from an image, or as a copy of an instance or a snapshot in any project, which
//!   takes its source's configuration but the volatile keys Incus keeps to it, and its devices,
//!   under the new instance's own (`createFromCopy`, `InstanceIncludeWhenCopying`);
//! - it is read with an `ETag` over what a change to it can change, its configuration, devices and
//!   profiles, and a change names it or is refused (`instancePatch`, `EtagCheck`);
//! - starting it says when it last started, and its last power state, in its configuration
//!   (`recordLastState`), and `instance-started`; then its system says it's ready through
//!   Incus's guest API (`/dev/incus`), at once unless the test holds it ([`Model::hold_ready`]):
//!   it's "Ready", `volatile.last_state.ready` is true, and `instance-ready` is said; stopping it
//!   records the state, clears its readiness, ends its execs, and says `instance-stopped`;
//! - a reboot stops every instance and starts those Incus starts as it starts again
//!   (`instanceShouldAutoStart`), before Incus says it's ready (`/internal/ready`); held by the
//!   test ([`Model::hold_starts`]), each is busy starting meanwhile, and a change to a profile it
//!   uses is saved but fails, naming it (`doProfileUpdate`); a restart of Incus's daemon leaves
//!   them running, but ends their execs and forgets their readiness (`daemon.init`);
//! - a snapshot keeps its configuration and devices as they were, and `instance-snapshot-created`
//!   is said of it, unnamed, as Incus says a snapshot's events;
//! - its execs, in one that runs, and its files, whether it runs or not, are as the model runs
//!   them;
//! - one that isn't there is refused with 404 and Incus's words, which name it and its project
//!   (`LoadByProjectAndName`), and a project that isn't there lists none and refuses the rest.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::Weak;

use serde_json::{Value, json};

use super::{Container, Model, Objects, Runs, Snapshot, done, not_found, succeeded};
use crate::testing::{Exec, Program, Reply, Request, here};
use crate::{Config, Devices};

/// Go's zero time, which Incus says an instance that never started last started at.
const NEVER: &str = "0001-01-01T00:00:00Z";
/// The key Incus records an instance's last power state in.
const POWER: &str = "volatile.last_state.power";
/// The key Incus records, while it runs, that an instance's system said it's ready in.
const READY: &str = "volatile.last_state.ready";

impl Model {
    pub(super) fn instance(
        &self,
        method: &str,
        rest: &[&str],
        project: &str,
        request: &Request,
    ) -> Reply {
        let mut objects = self.objects.lock();
        let listing = (method, rest) == ("GET", &[][..]);
        if !listing && !objects.projects.contains_key(project) {
            return Reply::Error(404, "Project not found".to_owned());
        }
        let key = |name: &str| (project.to_owned(), name.to_owned());
        match (method, rest) {
            ("POST", []) => create(&mut objects, project, &request.json()),
            ("GET", []) => {
                let listed: Vec<Value> = (objects.instances.iter())
                    .filter(|((owner, _), _)| owner == project)
                    .map(|((_, name), instance)| rendered(name, instance))
                    .collect();
                Reply::Sync(Value::Array(listed))
            }
            ("GET", [name]) => match objects.instances.get(&key(name)) {
                Some(instance) => Reply::Tagged(rendered(name, instance), etag(instance)),
                None => no_instance(project, name),
            },
            ("PATCH", [name]) => match objects.instances.get_mut(&key(name)) {
                Some(instance) => patch(instance, request),
                None => no_instance(project, name),
            },
            ("DELETE", [name]) => match objects.instances.get(&key(name)) {
                Some(instance) if instance.status != "Stopped" => {
                    Reply::Error(400, "Instance is running".to_owned())
                }
                Some(_) => {
                    objects.instances.remove(&key(name));
                    succeeded()
                }
                None => no_instance(project, name),
            },
            ("PUT", [name, "state"]) => match objects.instances.get_mut(&key(name)) {
                Some(instance) => {
                    if request.json()["action"].as_str() == Some("start") {
                        self.start(project, name, instance);
                    } else {
                        self.stop(project, name, instance);
                    }
                    succeeded()
                }
                None => no_instance(project, name),
            },
            (_, [name, "snapshots"]) => match objects.instances.get_mut(&key(name)) {
                Some(instance) => self.snapshots(method, (project, name), instance, request),
                None => no_instance(project, name),
            },
            ("POST", [name, "exec"]) => {
                let running = match objects.instances.get(&key(name)) {
                    Some(instance) => instance.status != "Stopped",
                    None => return no_instance(project, name),
                };
                drop(objects);
                match Exec::of(request) {
                    Some(exec) if running => Reply::Exec(self.program(exec)),
                    Some(_) => Reply::Error(400, "Instance is not running".to_owned()),
                    None => Reply::Error(400, "An exec that doesn't read".to_owned()),
                }
            }
            (_, [name, "files"]) => {
                let there = objects.instances.contains_key(&key(name));
                drop(objects);
                match (&self.runs, there) {
                    (_, false) => no_instance(project, name),
                    (Runs::Here(_), true) => here::files(request),
                    (Runs::Programs(_), true) if method == "POST" => done(),
                    (Runs::Programs(_), true) => not_found(),
                }
            }
            _ => not_found(),
        }
    }

    /// What `exec` runs.
    fn program(&self, exec: Exec) -> Program {
        match &self.runs {
            Runs::Programs(programs) => programs(self, &exec),
            Runs::Here(answers) => answers(self, &exec).unwrap_or_else(|| here::real(exec)),
        }
    }

    /// Reboots the machine: every instance stops, its execs ended, its last power state kept
    /// as Incus keeps it through its own shutdown, and the listeners of its events closed;
    /// then those Incus starts as it starts again do, those whose expanded `boot.autostart` is
    /// true, and those that leave it unset and were running.
    /// While the test holds what Incus starts as it starts ([`hold_starts`](Model::hold_starts)),
    /// those are left busy starting, and Incus isn't ready, until it lets them go.
    pub fn reboot(&self) {
        self.close_listeners();
        let held = *self.holds_starts.lock();
        let mut objects = self.objects.lock();
        let Objects {
            instances,
            profiles,
            starting,
            ..
        } = &mut *objects;
        let mut to_start = BTreeSet::new();
        for ((project, name), instance) in instances.iter_mut() {
            if instance.status != "Stopped" {
                self.halt(project, name, instance);
            }
            let autostart = expanded(profiles, project, instance, "boot.autostart");
            let last = instance.config.get(POWER).map(String::as_str);
            let starts = autostart.map_or(last == Some("RUNNING"), is_true);
            if starts && held {
                to_start.insert((project.clone(), name.clone()));
            } else if starts {
                self.start(project, name, instance);
            }
        }
        *starting = held.then_some(to_start);
    }

    /// Holds what Incus starts as it starts, as a server's boot finds Incus starting them one by
    /// one: from its next [`reboot`](Model::reboot) until
    /// [`release_starts`](Model::release_starts), Incus isn't ready, and each instance it's to
    /// start is busy starting, which a change to a profile it uses fails on.
    pub fn hold_starts(&self) {
        *self.holds_starts.lock() = true;
    }

    /// Has Incus start what it held, then be ready.
    pub fn release_starts(&self) {
        *self.holds_starts.lock() = false;
        let mut objects = self.objects.lock();
        let Objects {
            instances,
            starting,
            ..
        } = &mut *objects;
        for (project, name) in starting.take().unwrap_or_default() {
            if let Some(instance) = instances.get_mut(&(project.clone(), name.clone())) {
                self.start(&project, &name, instance);
            }
        }
    }

    /// Whether Incus is ready, as `/internal/ready` answers it: not while it starts what the
    /// test holds, which each stand-in sees said ("not ready yet").
    pub(super) fn ready_or_not(&self) -> Reply {
        if self.objects.lock().starting.is_none() {
            return done();
        }
        for standin in self.standins.lock().iter().filter_map(Weak::upgrade) {
            standin.event("not ready yet");
        }
        Reply::Error(503, "Daemon not ready yet".to_owned())
    }

    /// Restarts Incus's daemon, as `systemctl restart incus` does, its instances left as they
    /// are: those that run go on running, but their execs and the listeners of its events end
    /// with the daemon's connections, and it forgets that their systems said they're ready, as
    /// Incus 6.0.4 does as it starts (`daemon.init` clears `volatile.last_state.ready`): each is
    /// "Running" until its system says so again ([`say_ready`](Model::say_ready)).
    pub fn restart(&self) {
        self.close_listeners();
        let mut objects = self.objects.lock();
        for ((project, name), instance) in &mut objects.instances {
            if instance.status != "Stopped" {
                "Running".clone_into(&mut instance.status);
                instance.config.remove(READY);
                self.end_execs(project, name);
            }
        }
    }

    /// Starts `project`'s instance `name`, then has its system say it's ready unless the test
    /// holds it.
    fn start(&self, project: &str, name: &str, instance: &mut Container) {
        "Running".clone_into(&mut instance.status);
        instance.config.insert(POWER.to_owned(), "RUNNING".to_owned());
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
        instance.last_used_at = Some(now);
        self.lifecycle(project, "instance-started", name);
        let held = (self.held.lock()).contains(&(project.to_owned(), name.to_owned()));
        if !held {
            self.ready(project, name, instance);
        }
    }

    /// Has the system of `project`'s running instance `name` say it's ready, as its guest does
    /// with a `PATCH` of `/1.0` to `{"state":"Ready"}` on `/dev/incus/sock`.
    pub(super) fn ready(&self, project: &str, name: &str, instance: &mut Container) {
        "Ready".clone_into(&mut instance.status);
        instance.config.insert(READY.to_owned(), "true".to_owned());
        self.lifecycle(project, "instance-ready", name);
    }

    /// Takes a snapshot of `project`'s instance `name`, which says `instance-snapshot-created`
    /// of it without a name, or lists its snapshots.
    fn snapshots(
        &self,
        method: &str,
        (project, name): (&str, &str),
        instance: &mut Container,
        request: &Request,
    ) -> Reply {
        match method {
            "POST" => {
                let snapshot = request.json()["name"].as_str().unwrap_or_default().to_owned();
                let path = format!("/1.0/instances/{name}/snapshots/{snapshot}");
                let source = format!("{path}?project={project}");
                instance.snapshots.push(Snapshot {
                    name: snapshot,
                    config: instance.config.clone(),
                    devices: instance.devices.clone(),
                });
                self.said(project, "instance-snapshot-created", None, &source);
                succeeded()
            }
            "GET" => {
                let created = "2026-12-08T18:00:00Z";
                let snapshots: Vec<Value> = (instance.snapshots.iter())
                    .map(|snapshot| json!({ "name": snapshot.name, "created_at": created }))
                    .collect();
                Reply::Sync(Value::Array(snapshots))
            }
            _ => not_found(),
        }
    }

    /// Stops `project`'s instance `name`, its last power state recorded.
    fn stop(&self, project: &str, name: &str, instance: &mut Container) {
        instance.config.insert(POWER.to_owned(), "STOPPED".to_owned());
        self.halt(project, name, instance);
    }

    /// Stops `project`'s instance `name`, its last power state left as it was: its system's
    /// readiness cleared, its execs ended.
    fn halt(&self, project: &str, name: &str, instance: &mut Container) {
        "Stopped".clone_into(&mut instance.status);
        instance.config.remove(READY);
        self.end_execs(project, name);
        self.lifecycle(project, "instance-stopped", name);
    }
}

/// What Incus answers a request for the instance `name` that `project` doesn't have
/// (`LoadByProjectAndName`).
fn no_instance(project: &str, name: &str) -> Reply {
    let fetch = format!("Failed to fetch instance \"{name}\" in project \"{project}\"");
    Reply::Error(404, format!("{fetch}: Instance not found"))
}

/// Makes the instance `body` describes in `project`, stopped.
fn create(objects: &mut Objects, project: &str, body: &Value) -> Reply {
    let key = |name: &str| (project.to_owned(), name.to_owned());
    let name = body["name"].as_str().unwrap_or_default();
    if objects.instances.contains_key(&key(name)) {
        return Reply::Error(409, "Instance already exists".to_owned());
    }
    let profiles: Vec<String> = parsed(&body["profiles"]);
    let missing = (profiles.iter()).any(|profile| !objects.profiles.contains_key(&key(profile)));
    if missing {
        return Reply::Error(400, "Requested profile doesn't exist".to_owned());
    }
    let mut config: Config = parsed(&body["config"]);
    let mut devices: Devices = parsed(&body["devices"]);
    let source = &body["source"];
    if source["type"] == "copy" {
        let (taken, their_devices) = match copied(objects, project, source) {
            Ok(copied) => copied,
            Err(refused) => return refused,
        };
        for (key, value) in taken.iter().filter(|(key, _)| kept_in_copies(key)) {
            config.entry(key.clone()).or_insert_with(|| value.clone());
        }
        for (device, settings) in their_devices {
            devices.entry(device.clone()).or_insert_with(|| settings.clone());
        }
    }
    let instance = Container {
        status: "Stopped".to_owned(),
        profiles,
        config,
        devices,
        source: source.clone(),
        last_used_at: None,
        snapshots: Vec::new(),
    };
    objects.instances.insert(key(name), instance);
    succeeded()
}

/// The configuration and devices of the instance, or the snapshot `<instance>/<snapshot>`, a
/// copy's `source` names: in its `project`, the new instance's when it names none.
fn copied<'a>(
    objects: &'a Objects,
    project: &str,
    source: &Value,
) -> Result<(&'a Config, &'a Devices), Reply> {
    let from = source["project"].as_str().unwrap_or(project);
    let named = source["source"].as_str().unwrap_or_default();
    let (instance, snapshot) = match named.split_once('/') {
        Some((instance, snapshot)) => (instance, Some(snapshot)),
        None => (named, None),
    };
    let key = (from.to_owned(), instance.to_owned());
    let Some(instance) = objects.instances.get(&key) else {
        return Err(Reply::Error(404, "Instance not found".to_owned()));
    };
    let Some(snapshot) = snapshot else {
        return Ok((&instance.config, &instance.devices));
    };
    match instance.snapshots.iter().find(|taken| taken.name == snapshot) {
        Some(taken) => Ok((&taken.config, &taken.devices)),
        None => Err(Reply::Error(404, "Instance snapshot not found".to_owned())),
    }
}

/// Whether a copy on the same server takes its source's key `key`
/// (`InstanceIncludeWhenCopying`): every key but the volatile ones, of which the base image and
/// the last idmap.
fn kept_in_copies(key: &str) -> bool {
    matches!(key, "volatile.base_image" | "volatile.last_state.idmap")
        || !key.starts_with("volatile.")
}

/// Sets the configuration and devices `request` names over `instance`'s, keeping the others,
/// unless its `If-Match` names another `ETag` than `instance`'s.
fn patch(instance: &mut Container, request: &Request) -> Reply {
    let named = request.header("If-Match").map(|tag| tag.trim_matches('"'));
    if named.is_some_and(|named| named != etag(instance)) {
        return Reply::Error(412, "ETag doesn't match".to_owned());
    }
    let body = request.json();
    instance.config.extend(parsed::<Config>(&body["config"]));
    instance.devices.extend(parsed::<Devices>(&body["devices"]));
    done()
}


/// The value of `key` in `instance`'s expanded configuration: its own, or that of the last of
/// its profiles, in `project`, that sets it.
fn expanded<'a>(
    profiles: &'a BTreeMap<(String, String), (Config, Devices)>,
    project: &str,
    instance: &'a Container,
    key: &str,
) -> Option<&'a str> {
    let theirs = (instance.profiles.iter().rev())
        .filter_map(|profile| profiles.get(&(project.to_owned(), profile.clone())))
        .find_map(|(config, _)| config.get(key));
    instance.config.get(key).or(theirs).map(String::as_str)
}

/// Whether Incus reads `value` as true (`util.IsTrue`).
fn is_true(value: &str) -> bool {
    matches!(value.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on")
}

/// The `ETag` Incus gives `instance`: a digest of its configuration, devices and profiles.
fn etag(instance: &Container) -> String {
    let mut hasher = DefaultHasher::new();
    (&instance.config, &instance.devices, &instance.profiles).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// `instance`, named `name`, as Incus renders it with its state.
fn rendered(name: &str, instance: &Container) -> Value {
    json!({
        "name": name, "status": instance.status, "type": "container",
        "profiles": instance.profiles, "config": instance.config, "devices": instance.devices,
        "last_used_at": instance.last_used_at.as_deref().unwrap_or(NEVER),
        "state": { "status": instance.status, "network": null },
    })
}

/// `value` read as a `T`, empty when it isn't one, as the model reads a request's parts.
fn parsed<T: serde::de::DeserializeOwned + Default>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_default()
}
