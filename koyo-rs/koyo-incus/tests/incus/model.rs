//! The model of Incus's objects, through the client: what it keeps, what it refuses as Incus
//! does, what a copy takes from its source, the `ETag` a change names, when an instance last
//! started, what stopping and a reboot do to it, Incus not ready while it starts what it starts as
//! it starts, and the programs its execs run.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_incus::testing::{Container, Model, Program, Snapshot, Standin};
use koyo_incus::{
    Cause, Client, Command, Config, Contents, Devices, NewInstance, Push, Resources, Source,
    StateChange,
};
use serde_json::json;

use super::config;

const MACHINE: Resources = Resources { cores: 4 };

const IMAGE: Source<'static> = Source::Image {
    server: "https://images.linuxcontainers.org",
    protocol: "simplestreams",
    alias: "debian/13",
};

fn command(argv: &[&str], cwd: &str) -> Command {
    Command {
        argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
        user: 0,
        group: 0,
        cwd: cwd.to_owned(),
    }
}

/// A stand-in serving `model`, its client's project `koyo` made with profiles of its own.
fn serving(name: &str, model: &Arc<Model>) -> (Standin, Client) {
    let standin = Standin::model(name, model).unwrap();
    let client = standin.client();
    client.ensure_project(&config(&[("features.profiles", "true")])).unwrap();
    (standin, client)
}

/// Makes the container `name` of the image with the profile `default` and `own` configuration.
fn make(client: &Client, name: &str, own: &Config) {
    let new = NewInstance { name, source: IMAGE, profiles: &["default"], config: own, devices: &Devices::new() };
    client.create_instance(&new).unwrap();
}

fn container(status: &str, config: Config, snapshots: Vec<Snapshot>) -> Container {
    Container {
        status: status.to_owned(),
        profiles: vec!["default".to_owned()],
        config,
        devices: Devices::new(),
        source: json!(null),
        last_used_at: None,
        snapshots,
    }
}

fn disk(source: &str, path: &str) -> Config {
    config(&[("type", "disk"), ("source", source), ("path", path), ("readonly", "true")])
}

#[test]
fn the_model_keeps_what_it_makes_and_refuses_what_incus_refuses() {
    let model = Model::new("6.0.4", MACHINE, |_, exec| match exec.argv[0].as_str() {
        "say" => Program::Exits { status: 4, stdout: b"said\n".to_vec(), stderr: Vec::new() },
        _ => Program::exits(0),
    });
    let standin = Standin::model("model", &model).unwrap();
    let client = Client::new(&standin.socket, "work");
    assert_eq!(client.server().unwrap().version.as_deref(), Some("6.0.4"));
    assert_eq!(client.resources().unwrap(), MACHINE);
    let incus = |code, message: &str| Cause::Incus { code, message: message.to_owned() };
    assert_eq!(client.pool("koyo").unwrap_err().cause, incus(404, "Storage pool not found"));
    assert_eq!(client.pool_space("koyo").unwrap_err().cause, incus(500, "Storage pool not found"));
    assert_eq!(client.instances().unwrap(), []);
    assert_eq!(client.instance("box").unwrap_err().cause, incus(404, "Project not found"));

    client.ensure_project(&config(&[("features.profiles", "true")])).unwrap();
    assert_eq!(model.profile("work", "default"), Some((config(&[]), Devices::new())));
    let (none, no_devices) = (config(&[]), Devices::new());
    let new = |profiles| NewInstance { name: "box", source: IMAGE, profiles, config: &none, devices: &no_devices };
    let refused = client.create_instance(&new(&["koyo"])).unwrap_err();
    assert_eq!(refused.to_string(), "create instance box: Requested profile doesn't exist");
    client.create_instance(&new(&["default"])).unwrap();
    assert!(client.create_instance(&new(&["default"])).is_err());

    let stopped = client.exec("box", &command(&["say"], "/root")).err().unwrap();
    assert_eq!(stopped.to_string(), "exec say in instance box: Instance is not running");
    client.change_state("box", StateChange::Start).unwrap();
    let mut said = client.exec("box", &command(&["say"], "/root")).unwrap();
    let mut output = String::new();
    said.stdout.read_to_string(&mut output).unwrap();
    assert_eq!((output.as_str(), said.process.wait()), ("said\n", Ok(4)));

    assert!(client.delete_instance("box").unwrap_err().to_string().ends_with("Instance is running"));
    client.change_state("box", StateChange::ForceStop).unwrap();
    client.create_snapshot("box", "ready").unwrap();
    let stopped = config(&[("volatile.last_state.power", "STOPPED")]);
    let ready = Snapshot { name: "ready".to_owned(), config: stopped, devices: Devices::new() };
    assert_eq!(model.instances("work")["box"].snapshots, [ready]);
    client.delete_instance("box").unwrap();
    assert!(model.instances("work").is_empty());
    let gone = r#"Failed to fetch instance "box" in project "work": Instance not found"#;
    assert_eq!(client.instance("box").unwrap_err().cause, incus(404, gone));
    assert_eq!(client.snapshots("box").unwrap_err().cause, incus(404, gone));
}

#[test]
fn a_copy_across_projects_takes_its_snapshot_s_configuration_and_devices_under_its_own() {
    let model = Model::new("6.0.4", MACHINE, |_, _| Program::exits(0));
    let (standin, client) = serving("model-copy", &model);
    let environments = Client::new(&standin.socket, "koyo-environments");
    environments.ensure_project(&config(&[("features.profiles", "true")])).unwrap();
    let taken = config(&[
        ("image.os", "Debian"),
        ("limits.cpu", "2"),
        ("volatile.base_image", "2db3618d"),
        ("volatile.last_state.idmap", "[]"),
        ("volatile.uuid", "1c6a0f7e"),
        ("volatile.eth0.hwaddr", "00:16:3e:5a:01:02"),
    ]);
    let repository = disk("/var/lib/koyo/projects/web.git", "/var/lib/koyo/server.git");
    let cache = disk("/var/cache/koyo", "/cache");
    let ready = Snapshot {
        name: "ready".to_owned(),
        config: taken,
        devices: Devices::from([("repository".to_owned(), repository), ("cache".to_owned(), cache.clone())]),
    };
    let since = config(&[("user.koyo.used", "2026-12-08T18:00:00Z")]);
    model.add_instance("koyo-environments", "env-web", container("Stopped", since, vec![ready]));

    let own = config(&[("boot.autostart", "true"), ("limits.cpu", "4"), ("user.koyo.worktree", "w1")]);
    let shared = disk("/var/lib/koyo/projects/api.git", "/var/lib/koyo/server.git");
    let reports = config(&[("type", "proxy"), ("bind", "container"), ("uid", "1000")]);
    let devices = Devices::from([("repository".to_owned(), shared.clone()), ("koyo-reports".to_owned(), reports.clone())]);
    let copy = |snapshot| NewInstance {
        name: "web",
        source: Source::Snapshot { project: "koyo-environments", instance: "env-web", snapshot },
        profiles: &["default"],
        config: &own,
        devices: &devices,
    };
    let missing = client.create_instance(&copy("gone")).unwrap_err();
    assert_eq!(missing.cause, Cause::Incus { code: 404, message: "Instance snapshot not found".to_owned() });
    client.create_instance(&copy("ready")).unwrap();

    let (web, _) = client.instance("web").unwrap();
    let expected = config(&[
        ("boot.autostart", "true"),
        ("image.os", "Debian"),
        ("limits.cpu", "4"),
        ("user.koyo.worktree", "w1"),
        ("volatile.base_image", "2db3618d"),
        ("volatile.last_state.idmap", "[]"),
    ]);
    assert_eq!(web.config, expected);
    let kept = [("cache", cache), ("koyo-reports", reports), ("repository", shared)];
    assert_eq!(web.devices, kept.map(|(name, device)| (name.to_owned(), device)).into());
    assert_eq!(model.instances("koyo-environments")["env-web"].config["user.koyo.used"], "2026-12-08T18:00:00Z");
}

#[test]
fn an_instance_s_configuration_changes_only_with_the_etag_it_was_read_with() {
    let model = Model::new("6.0.4", MACHINE, |_, _| Program::exits(0));
    let (_standin, client) = serving("model-etag", &model);
    make(&client, "env-web", &config(&[("user.koyo.project", "web")]));
    let (_, read) = client.instance("env-web").unwrap();
    client.update_instance_config("env-web", &read, &config(&[("user.koyo.used", "1")])).unwrap();
    let (changed, now) = client.instance("env-web").unwrap();
    assert_eq!(changed.config, config(&[("user.koyo.project", "web"), ("user.koyo.used", "1")]));
    assert_ne!(now, read);

    let stale = client.update_instance_config("env-web", &read, &config(&[("user.koyo.used", "2")])).unwrap_err();
    assert_eq!(stale.cause, Cause::Incus { code: 412, message: "ETag doesn't match".to_owned() });
    assert_eq!(model.instances("koyo")["env-web"].config["user.koyo.used"], "1");
    client.update_instance_config("env-web", &now, &config(&[("user.koyo.used", "2")])).unwrap();
    assert_eq!(model.instances("koyo")["env-web"].config["user.koyo.used"], "2");
}

#[test]
fn an_instance_s_last_use_moves_at_each_start() {
    let model = Model::new("6.0.4", MACHINE, |_, _| Program::exits(0));
    let (_standin, client) = serving("model-last-used", &model);
    make(&client, "web", &config(&[]));
    let last_used = || client.instance("web").unwrap().0.last_used_at;
    assert_eq!(last_used(), "0001-01-01T00:00:00Z");
    client.change_state("web", StateChange::Start).unwrap();
    let first = last_used();
    client.change_state("web", StateChange::ForceStop).unwrap();
    assert_eq!(last_used(), first);
    client.change_state("web", StateChange::Start).unwrap();
    let second = last_used();
    assert!(first.starts_with("20") && second > first, "{first} then {second}");
}

#[test]
fn stopping_an_instance_ends_its_execs() {
    let model = Model::here("6.0.4", MACHINE);
    let (standin, client) = serving("model-stop", &model);
    let folder = standin.socket.parent().unwrap().to_str().unwrap().to_owned();
    for name in ["web", "api"] {
        make(&client, name, &config(&[]));
        client.change_state(name, StateChange::Start).unwrap();
    }
    let sleeping = client.exec("web", &command(&["/bin/sleep", "600"], &folder)).unwrap();
    let other = client.exec("api", &command(&["/bin/sleep", "600"], &folder)).unwrap();
    client.change_state("web", StateChange::Stop { timeout: Duration::from_secs(30) }).unwrap();
    assert_eq!(sleeping.process.wait(), Ok(137));
    client.change_state("api", StateChange::ForceStop).unwrap();
    assert_eq!(other.process.wait(), Ok(137));
}

#[test]
fn a_reboot_ends_every_exec_and_starts_what_incus_starts_at_boot() {
    let model = Model::new("6.0.4", MACHINE, |_, _| Program::Echo { status: 0 });
    let (_standin, client) = serving("model-reboot", &model);
    let autostart = |value: &str| config(&[("boot.autostart", value)]);
    model.add_profile("koyo", "kept", autostart("true"), Devices::new());
    let (start, stop) = (StateChange::Start, StateChange::ForceStop);
    let instances = [
        ("always", autostart("true"), "default", &[start][..]),
        ("waiting", autostart("true"), "default", &[]),
        ("parked", autostart("false"), "default", &[start]),
        ("restored", config(&[]), "default", &[start]),
        ("left", config(&[]), "default", &[start, stop]),
        ("profiled", config(&[]), "kept", &[]),
    ];
    for (name, own, profile, changes) in instances {
        let new = NewInstance { name, source: IMAGE, profiles: &[profile], config: &own, devices: &Devices::new() };
        client.create_instance(&new).unwrap();
        for change in changes {
            client.change_state(name, *change).unwrap();
        }
    }
    let echoing = client.exec("parked", &command(&["echo"], "/root")).unwrap();
    let up = client.exec("always", &command(&["echo"], "/root")).unwrap();
    let before = model.instances("koyo");
    model.reboot();
    assert_eq!((echoing.process.wait(), up.process.wait()), (Ok(137), Ok(137)));
    let after: BTreeMap<String, (String, bool)> = (model.instances("koyo").into_iter())
        .map(|(name, kept)| {
            let moved = kept.last_used_at != before[&name].last_used_at;
            (name, (kept.status, moved))
        })
        .collect();
    let started = |name: &str| (name.to_owned(), ("Ready".to_owned(), true));
    let stopped = |name: &str| (name.to_owned(), ("Stopped".to_owned(), false));
    let expected = [
        started("always"),
        stopped("left"),
        stopped("parked"),
        started("profiled"),
        started("restored"),
        started("waiting"),
    ];
    assert_eq!(after, expected.into());
}

/// Held by the test, what Incus starts as it starts waits, and Incus isn't ready till then: a
/// change to a profile one of them uses is saved but refused, naming it, as Incus 6.0.4 refuses
/// it, and the client's wait for Incus to be ready ends unready at its deadline; once Incus has
/// started them, it's ready.
#[test]
fn incus_starting_what_it_starts_isn_t_ready_and_refuses_a_change_to_what_they_use() {
    let model = Model::new("6.0.4", MACHINE, |_, _| Program::Echo { status: 0 });
    let (_standin, client) = serving("model-starting", &model);
    model.add_profile("koyo", "kept", config(&[]), Devices::new());
    let booted = Container {
        profiles: vec!["default".to_owned(), "kept".to_owned()],
        ..container("Running", config(&[("boot.autostart", "true")]), Vec::new())
    };
    model.add_instance("koyo", "booted", booted);
    model.hold_starts();
    model.reboot();
    let soon = Instant::now() + Duration::from_millis(600);
    assert_eq!(client.wait_ready(soon), Ok(false));
    assert!(Instant::now() >= soon);
    let memory = config(&[("limits.memory", "1073741824")]);
    let refused = client.put_profile("kept", &memory, &Devices::new()).unwrap_err();
    let busy = "The following instances failed to update (profile change still saved):\n - Project: koyo, Instance: booted: Failed to create instance update operation: Instance is busy running a \"start\" operation\n";
    assert_eq!(refused.cause, Cause::Incus { code: 500, message: busy.to_owned() });
    assert_eq!(model.profile("koyo", "kept").unwrap().0, memory);
    assert_eq!(model.instances("koyo")["booted"].status, "Stopped");
    model.release_starts();
    assert_eq!(client.wait_ready(Instant::now()), Ok(true));
    assert_eq!(model.instances("koyo")["booted"].status, "Ready");
}

#[test]
fn the_model_here_runs_its_execs_and_files_on_this_machine() {
    let model = Model::here("6.0.4", MACHINE);
    let (standin, client) = serving("model-here", &model);
    let folder = standin.socket.with_file_name("web");
    fs::create_dir(&folder).unwrap();
    let folder = folder.to_str().unwrap().to_owned();
    let greeting = format!("{folder}/greeting");
    make(&client, "web", &config(&[]));
    let push = Push { path: &greeting, uid: 1000, gid: 1000, mode: 0o600, create_dirs: false };
    client.push_file("web", &push, Contents::Bytes(b"hello\n")).unwrap();
    assert!(client.exec("web", &command(&["/bin/cat", "greeting"], &folder)).is_err());

    client.change_state("web", StateChange::Start).unwrap();
    let script = "cat greeting; printf 'there\\n' >> greeting";
    let mut ran = client.exec("web", &command(&["/bin/sh", "-c", script], &folder)).unwrap();
    let mut output = String::new();
    ran.stdout.read_to_string(&mut output).unwrap();
    assert_eq!((output.as_str(), ran.process.wait()), ("hello\n", Ok(0)));
    assert_eq!(client.pull_file("web", &greeting).unwrap(), b"hello\nthere\n");
    let elsewhere = client.pull_file("api", &greeting).unwrap_err();
    let gone = r#"Failed to fetch instance "api" in project "koyo": Instance not found"#;
    assert_eq!(elsewhere.cause, Cause::Incus { code: 404, message: gone.to_owned() });
}
