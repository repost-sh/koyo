//! The server, the project, pools, networks, profiles, instances and snapshots: each request as
//! Incus's API takes it, each answer read as it gives it, and its refusals.

use std::time::Duration;

use koyo_incus::{
    Address, Auth, Cause, Client, Devices, IncusError, Instance, Interface, Network, NewInstance,
    Resources, Server, Snapshot, Source, Space, State, StateChange, StoragePool,
};
use serde_json::json;

use koyo_incus::testing::{Reply, Standin};
use super::{change, changes, config};

fn succeeded() -> Reply {
    Reply::Operation(json!({ "status": "Success", "status_code": 200, "err": "", "metadata": null }))
}

#[test]
fn the_server_says_its_versions_and_trust_in_chunks() {
    let standin = Standin::start("server", |_| {
        Reply::Chunked(json!({
            "api_version": "1.0", "api_status": "stable", "auth": "trusted",
            "api_extensions": ["instances", "projects"],
            "environment": { "server_version": "6.0.4", "kernel": "Linux" },
        }))
    }).unwrap();
    let server = standin.client().server().unwrap();
    let expected = Server {
        api_version: "1.0".to_owned(),
        auth: Auth::Trusted,
        version: Some("6.0.4".to_owned()),
    };
    assert_eq!(server, expected);
    assert_eq!(changes(&standin), [change("GET", "/1.0", json!(null))]);
}

#[test]
fn the_server_says_its_machine_s_cores_and_memory() {
    let standin = Standin::start("resources", |_| {
        Reply::Sync(json!({
            "cpu": { "architecture": "x86_64", "sockets": [{ "name": "AMD EPYC Processor (with IBPB)", "cores": [] }], "total": 8 },
            "memory": { "hugepages_total": 0, "used": 1153773568, "total": 25769803776_u64 },
            "storage": { "disks": [], "total": 1 },
        }))
    })
    .unwrap();
    let resources = standin.client().resources().unwrap();
    assert_eq!(resources, Resources { cores: 8, memory: 25769803776 });
    assert_eq!(changes(&standin), [change("GET", "/1.0/resources", json!(null))]);
}

#[test]
fn the_project_is_made_when_missing_and_its_features_set_when_they_differ() {
    let features = config(&[("features.images", "true"), ("features.networks", "false")]);
    let missing = Standin::start("project-missing", |request| match request.method.as_str() {
        "GET" => Reply::Error(404, "Project not found".to_owned()),
        _ => Reply::Sync(json!({})),
    }).unwrap();
    missing.client().ensure_project(&features).unwrap();
    let made = json!({ "name": "koyo", "config": features });
    assert_eq!(
        changes(&missing),
        [change("GET", "/1.0/projects/koyo", json!(null)), change("POST", "/1.0/projects", made)]
    );

    let differs = Standin::start("project-differs", |request| match request.method.as_str() {
        "GET" => Reply::Tagged(json!({ "name": "koyo", "config": { "features.images": "false" } }), "p1".to_owned()),
        _ => Reply::Sync(json!({})),
    }).unwrap();
    differs.client().ensure_project(&features).unwrap();
    let patch = &differs.changes()[1];
    assert_eq!((patch.method.as_str(), patch.target.as_str()), ("PATCH", "/1.0/projects/koyo"));
    assert_eq!(patch.header("If-Match"), Some("\"p1\""));
    assert_eq!(patch.json(), json!({ "config": features }));

    let same = Standin::start("project-same", |_| {
        Reply::Tagged(json!({ "name": "koyo", "config": { "features.images": "true", "features.networks": "false", "features.profiles": "true" } }), "p1".to_owned())
    }).unwrap();
    same.client().ensure_project(&features).unwrap();
    assert_eq!(changes(&same), [change("GET", "/1.0/projects/koyo", json!(null))]);
}

#[test]
fn a_pool_is_made_with_its_size_and_read_back_with_its_space() {
    let standin = Standin::start("pool", |request| match (request.method.as_str(), request.path()) {
        ("POST", _) => Reply::Sync(json!(null)),
        (_, "/1.0/storage-pools/koyo") => Reply::Sync(json!({
            "config": { "size": "279172874240" }, "description": "", "name": "koyo", "driver": "btrfs",
            "used_by": [], "status": "Created", "locations": ["none"],
        })),
        _ => Reply::Sync(json!({ "space": { "used": 450797568, "total": 279172874240_u64 }, "inodes": { "used": 0, "total": 0 } })),
    }).unwrap();
    let client = standin.client();
    let size = 260 * 1024 * 1024 * 1024;
    client
        .create_pool("koyo", "btrfs", size, &config(&[("btrfs.mount_options", "compress=zstd")]))
        .unwrap();
    let pool = client.pool("koyo").unwrap();
    let expected = StoragePool {
        name: "koyo".to_owned(),
        driver: "btrfs".to_owned(),
        status: "Created".to_owned(),
        config: config(&[("size", "279172874240")]),
    };
    assert_eq!(pool, expected);
    let space = client.pool_space("koyo").unwrap();
    assert_eq!(space, Space { used: 450797568, total: 279172874240 });
    let made = json!({
        "name": "koyo", "driver": "btrfs",
        "config": { "size": "279172874240", "btrfs.mount_options": "compress=zstd" },
    });
    assert_eq!(
        changes(&standin),
        [
            change("POST", "/1.0/storage-pools", made),
            change("GET", "/1.0/storage-pools/koyo", json!(null)),
            change("GET", "/1.0/storage-pools/koyo/resources", json!(null)),
        ]
    );
}

#[test]
fn a_bridge_is_made_in_the_project_and_read_back() {
    let standin = Standin::start("network", |request| match request.method.as_str() {
        "POST" => Reply::Sync(json!(null)),
        _ => Reply::Tagged(json!({
            "name": "koyobr0", "type": "bridge", "managed": true, "status": "Created",
            "config": { "ipv4.nat": "true" }, "used_by": [], "locations": ["none"], "project": "default",
        }), "n1".to_owned()),
    }).unwrap();
    let client = standin.client();
    let bridge = config(&[("ipv4.address", "auto"), ("ipv4.nat", "true")]);
    client.create_bridge("koyobr0", &bridge).unwrap();
    let network = client.network("koyobr0").unwrap();
    let expected = Network {
        name: "koyobr0".to_owned(),
        kind: "bridge".to_owned(),
        managed: true,
        status: "Created".to_owned(),
        config: config(&[("ipv4.nat", "true")]),
    };
    assert_eq!(network, expected);
    let made = json!({ "name": "koyobr0", "type": "bridge", "config": bridge });
    assert_eq!(
        changes(&standin),
        [
            change("POST", "/1.0/networks?project=koyo", made),
            change("GET", "/1.0/networks/koyobr0?project=koyo", json!(null)),
        ]
    );
}

#[test]
fn a_profile_is_made_or_replaced() {
    let profile_config = config(&[("limits.memory", "20GiB")]);
    let mut devices = Devices::new();
    devices.insert("root".to_owned(), config(&[("path", "/"), ("pool", "koyo"), ("type", "disk")]));
    let missing = Standin::start("profile-missing", |request| match request.method.as_str() {
        "GET" => Reply::Error(404, "Fetch profile: Profile not found".to_owned()),
        _ => Reply::Sync(json!(null)),
    }).unwrap();
    missing.client().put_profile("koyo", &profile_config, &devices).unwrap();
    let made = json!({ "name": "koyo", "config": profile_config, "devices": devices });
    assert_eq!(
        changes(&missing),
        [
            change("GET", "/1.0/profiles/koyo?project=koyo", json!(null)),
            change("POST", "/1.0/profiles?project=koyo", made),
        ]
    );

    let found = Standin::start("profile-found", |request| match request.method.as_str() {
        "GET" => Reply::Tagged(json!({ "name": "koyo", "config": {}, "devices": {} }), "f1".to_owned()),
        _ => Reply::Sync(json!(null)),
    }).unwrap();
    found.client().put_profile("koyo", &profile_config, &devices).unwrap();
    let put = &found.changes()[1];
    assert_eq!((put.method.as_str(), put.target.as_str()), ("PUT", "/1.0/profiles/koyo?project=koyo"));
    assert_eq!(put.header("If-Match"), Some("\"f1\""));
    assert_eq!(put.json(), json!({ "config": profile_config, "devices": devices }));

    let kept = json!({ "name": "koyo", "config": profile_config, "devices": devices });
    let same = Standin::start("profile-same", move |_| Reply::Tagged(kept.clone(), "s1".to_owned())).unwrap();
    same.client().put_profile("koyo", &profile_config, &devices).unwrap();
    assert_eq!(changes(&same), [change("GET", "/1.0/profiles/koyo?project=koyo", json!(null))]);
}

#[test]
fn an_instance_is_made_from_an_image_or_a_snapshot_in_another_project_and_its_operation_waited_for() {
    let standin = Standin::start("create", |_| succeeded()).unwrap();
    let client = standin.client();
    let instance_config = config(&[("user.koyo.worktree", "w1")]);
    let reports = config(&[("type", "proxy"), ("listen", "unix:/var/lib/koyo/agents/host.sock"), ("bind", "container")]);
    let devices = Devices::from([("koyo-reports".to_owned(), reports)]);
    let image = Source::Image {
        server: "https://images.linuxcontainers.org",
        protocol: "simplestreams",
        alias: "debian/13",
    };
    let copy = Source::Snapshot { project: "koyo-environments", instance: "env-web-0a1b2c", snapshot: "ready" };
    for (name, source, devices) in [("base", image, &Devices::new()), ("web", copy, &devices)] {
        let new = NewInstance { name, source, profiles: &["default", "koyo"], config: &instance_config, devices };
        client.create_instance(&new).unwrap();
    }
    let made = |name: &str, source, devices: &Devices| {
        json!({ "name": name, "type": "container", "source": source, "profiles": ["default", "koyo"], "config": instance_config, "devices": devices })
    };
    let image = json!({ "type": "image", "server": "https://images.linuxcontainers.org", "protocol": "simplestreams", "alias": "debian/13" });
    let copy = json!({ "type": "copy", "source": "env-web-0a1b2c/ready", "project": "koyo-environments" });
    assert_eq!(
        changes(&standin),
        [
            change("POST", "/1.0/instances?project=koyo", made("base", image, &Devices::new())),
            change("POST", "/1.0/instances?project=koyo", made("web", copy, &devices)),
        ]
    );
    let waits: Vec<String> = standin.requests().into_iter().map(|request| request.target).filter(|target| target.contains("/wait")).collect();
    assert_eq!(
        waits,
        ["/1.0/operations/op-1/wait?project=koyo&timeout=-1", "/1.0/operations/op-2/wait?project=koyo&timeout=-1"]
    );
}

#[test]
fn a_failed_operation_says_incus_s_message() {
    let standin = Standin::start("create-failed", |_| {
        Reply::Operation(json!({ "status": "Failure", "status_code": 400, "err": "Instance \"web\" already exists", "metadata": null }))
    }).unwrap();
    let new = NewInstance {
        name: "web",
        source: Source::Snapshot { project: "koyo-environments", instance: "env", snapshot: "ready" },
        profiles: &["koyo"],
        config: &config(&[]),
        devices: &Devices::new(),
    };
    let error = standin.client().create_instance(&new).unwrap_err();
    let expected = IncusError {
        operation: "create instance web".to_owned(),
        cause: Cause::Incus { code: 400, message: "Instance \"web\" already exists".to_owned() },
    };
    assert_eq!(error, expected);
    assert_eq!(error.to_string(), "create instance web: Instance \"web\" already exists");
}

#[test]
fn instances_are_listed_with_their_state_configuration_devices_and_last_start() {
    let standin = Standin::start("list", |_| {
        Reply::Sync(json!([
            {
                "name": "web", "status": "Running", "type": "container", "profiles": ["koyo"],
                "config": { "user.koyo.worktree": "w1" }, "expanded_config": { "limits.memory": "20GiB" },
                "devices": { "koyo-reports": { "type": "proxy", "bind": "container" } },
                "expanded_devices": { "root": { "type": "disk", "path": "/", "pool": "koyo" } },
                "last_used_at": "2026-12-08T18:31:07.408132651Z",
                "state": { "status": "Running", "pid": 4242, "network": {
                    "eth0": { "addresses": [{ "family": "inet", "address": "10.0.0.5", "netmask": "24", "scope": "global" }], "state": "up" },
                } },
            },
            {
                "name": "old", "status": "Stopped", "profiles": ["koyo"], "config": {}, "devices": {},
                "last_used_at": "0001-01-01T00:00:00Z", "state": { "status": "Stopped", "network": null },
            },
        ]))
    }).unwrap();
    let instances = standin.client().instances().unwrap();
    let eth0 = Interface {
        addresses: vec![Address { family: "inet".to_owned(), address: "10.0.0.5".to_owned() }],
    };
    let expected = [
        Instance {
            name: "web".to_owned(),
            status: "Running".to_owned(),
            config: config(&[("user.koyo.worktree", "w1")]),
            devices: Devices::from([("koyo-reports".to_owned(), config(&[("type", "proxy"), ("bind", "container")]))]),
            profiles: vec!["koyo".to_owned()],
            last_used_at: "2026-12-08T18:31:07.408132651Z".to_owned(),
            state: Some(State { status: "Running".to_owned(), network: Some([("eth0".to_owned(), eth0)].into()) }),
        },
        Instance {
            name: "old".to_owned(),
            status: "Stopped".to_owned(),
            config: config(&[]),
            devices: Devices::new(),
            profiles: vec!["koyo".to_owned()],
            last_used_at: "0001-01-01T00:00:00Z".to_owned(),
            state: Some(State { status: "Stopped".to_owned(), network: None }),
        },
    ];
    assert_eq!(instances, expected);
    assert_eq!(changes(&standin), [change("GET", "/1.0/instances?project=koyo&recursion=2", json!(null))]);
}

#[test]
fn an_instance_s_configuration_changes_only_as_it_was_read() {
    let standin = Standin::start("configure", |request| match request.method.as_str() {
        "GET" => Reply::Tagged(json!({ "name": "web", "status": "Running", "config": {}, "profiles": [], "last_used_at": "0001-01-01T00:00:00Z" }), "e1".to_owned()),
        _ => Reply::Error(412, "Precondition Failed".to_owned()),
    }).unwrap();
    let client = standin.client();
    let (instance, etag) = client.instance("web").unwrap();
    assert_eq!(instance.name, "web");
    let keys = config(&[("user.koyo.parked", "true")]);
    let error = client.update_instance_config("web", &etag, &keys).unwrap_err();
    assert_eq!(error.cause, Cause::Incus { code: 412, message: "Precondition Failed".to_owned() });
    let requests = standin.changes();
    assert_eq!(requests[0].target, "/1.0/instances/web?project=koyo&recursion=1");
    assert_eq!((requests[1].method.as_str(), requests[1].target.as_str()), ("PATCH", "/1.0/instances/web?project=koyo"));
    assert_eq!(requests[1].header("If-Match"), Some("\"e1\""));
    assert_eq!(requests[1].json(), json!({ "config": keys }));
}

#[test]
fn an_instance_starts_stops_and_is_deleted() {
    let standin = Standin::start("state", |_| succeeded()).unwrap();
    let client = standin.client();
    client.change_state("web", StateChange::Start).unwrap();
    client.change_state("web", StateChange::Stop { timeout: Duration::from_secs(30) }).unwrap();
    client.change_state("web", StateChange::ForceStop).unwrap();
    client.delete_instance("web").unwrap();
    let state = "/1.0/instances/web/state?project=koyo";
    assert_eq!(
        changes(&standin),
        [
            change("PUT", state, json!({ "action": "start" })),
            change("PUT", state, json!({ "action": "stop", "timeout": 30, "force": false })),
            change("PUT", state, json!({ "action": "stop", "force": true })),
            change("DELETE", "/1.0/instances/web?project=koyo", json!(null)),
        ]
    );
}

#[test]
fn snapshots_are_taken_listed_and_deleted() {
    let standin = Standin::start("snapshots", |request| match request.method.as_str() {
        "GET" => Reply::Sync(json!([{ "name": "ready", "created_at": "2026-12-08T18:00:00Z", "stateful": false, "size": -1 }])),
        _ => succeeded(),
    }).unwrap();
    let client = standin.client();
    client.create_snapshot("env-web", "ready").unwrap();
    let snapshots = client.snapshots("env-web").unwrap();
    client.delete_snapshot("env-web", "ready").unwrap();
    let ready = Snapshot { name: "ready".to_owned(), created_at: "2026-12-08T18:00:00Z".to_owned() };
    assert_eq!(snapshots, [ready]);
    assert_eq!(
        changes(&standin),
        [
            change("POST", "/1.0/instances/env-web/snapshots?project=koyo", json!({ "name": "ready", "stateful": false })),
            change("GET", "/1.0/instances/env-web/snapshots?project=koyo&recursion=1", json!(null)),
            change("DELETE", "/1.0/instances/env-web/snapshots/ready?project=koyo", json!(null)),
        ]
    );
}

#[test]
fn a_refusal_names_the_request_and_says_incus_s_message() {
    let standin = Standin::start("refusal", |_| Reply::Error(404, "Instance not found".to_owned())).unwrap();
    let error = standin.client().instance("gone").unwrap_err();
    assert!(error.is_not_found());
    assert_eq!(error.to_string(), "read instance gone: Instance not found");

    let nowhere = Client::new(standin.socket.with_file_name("nobody.sock"), "koyo");
    let error = nowhere.server().unwrap_err();
    assert_eq!(error.operation, "read the server");
    assert!(
        matches!(error.cause, Cause::Connection { kind: std::io::ErrorKind::NotFound, .. }),
        "{error:?}"
    );
}
