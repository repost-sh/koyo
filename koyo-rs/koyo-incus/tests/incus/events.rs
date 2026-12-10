//! A project's lifecycle events through the client, as the model says them: an instance started,
//! its system ready, at once or once the test lets it, again once asked after Incus restarted,
//! which ended the follow before, and stopped; a snapshot's, which names nothing; a read that
//! waits until its deadline when nothing comes; and Incus's pings, which the stand-in sends here
//! five times a second, answered meanwhile, however long the client reads nothing.

use std::time::{Duration, Instant};

use koyo_incus::testing::{Model, Program, Standin};
use koyo_incus::{Devices, Lifecycle, NewInstance, Resources, Source, StateChange};

use super::config;

const IMAGE: Source<'static> = Source::Image {
    server: "https://images.linuxcontainers.org",
    protocol: "simplestreams",
    alias: "debian/13",
};

fn heard(action: &str, name: Option<&str>) -> Lifecycle {
    Lifecycle { action: action.to_owned(), name: name.map(str::to_owned) }
}

#[test]
fn the_client_hears_its_project_s_lifecycle_events_until_a_deadline() {
    let model = Model::new("6.0.4", Resources { cores: 4 }, |_, _| Program::exits(0));
    let standin = Standin::model("events", &model).unwrap();
    let client = standin.client();
    client.ensure_project(&config(&[("features.profiles", "true")])).unwrap();
    let none = config(&[]);
    for name in ["web", "api"] {
        let new = NewInstance { name, source: IMAGE, profiles: &["default"], config: &none, devices: &Devices::new() };
        client.create_instance(&new).unwrap();
    }
    let mut events = client.lifecycle_events().unwrap();
    let soon = || Instant::now() + Duration::from_secs(20);

    client.change_state("web", StateChange::Start).unwrap();
    assert_eq!(events.next(soon()).unwrap(), Some(heard("instance-started", Some("web"))));
    assert_eq!(events.next(soon()).unwrap(), Some(heard("instance-ready", Some("web"))));
    standin.wait_for("pong events of koyo");
    let (web, _) = client.instance("web").unwrap();
    assert_eq!((web.status.as_str(), web.runs()), ("Ready", true));
    assert_eq!(web.config["volatile.last_state.ready"], "true");
    client.create_snapshot("web", "one").unwrap();
    assert_eq!(events.next(soon()).unwrap(), Some(heard("instance-snapshot-created", None)));

    model.restart();
    events.next(soon()).unwrap_err();
    let mut events = client.lifecycle_events().unwrap();
    let (web, _) = client.instance("web").unwrap();
    assert_eq!((web.status.as_str(), web.runs()), ("Running", true));
    assert!(!web.config.contains_key("volatile.last_state.ready"), "{:?}", web.config);
    model.say_ready("koyo", "web");
    assert_eq!(events.next(soon()).unwrap(), Some(heard("instance-ready", Some("web"))));
    assert_eq!(client.instance("web").unwrap().0.status, "Ready");

    model.hold_ready("koyo", "api");
    client.change_state("api", StateChange::Start).unwrap();
    assert_eq!(events.next(soon()).unwrap(), Some(heard("instance-started", Some("api"))));
    let deadline = Instant::now() + Duration::from_millis(300);
    assert_eq!(events.next(deadline).unwrap(), None);
    assert!(Instant::now() >= deadline);
    let (api, _) = client.instance("api").unwrap();
    assert_eq!((api.status.as_str(), api.runs()), ("Running", true));
    assert!(!api.config.contains_key("volatile.last_state.ready"), "{:?}", api.config);

    model.say_ready("koyo", "api");
    model.release_ready("koyo", "api");
    assert_eq!(events.next(soon()).unwrap(), Some(heard("instance-ready", Some("api"))));
    client.change_state("api", StateChange::ForceStop).unwrap();
    assert_eq!(events.next(soon()).unwrap(), Some(heard("instance-stopped", Some("api"))));
    let (api, _) = client.instance("api").unwrap();
    assert_eq!((api.status.as_str(), api.runs()), ("Stopped", false));
    assert!(!api.config.contains_key("volatile.last_state.ready"), "{:?}", api.config);
}

#[test]
fn the_client_follows_the_events_however_long_it_reads_none() {
    let model = Model::new("6.0.4", Resources { cores: 4 }, |_, _| Program::exits(0));
    let standin = Standin::model("events-quiet", &model).unwrap();
    standin.ping_listeners_every(Duration::from_millis(200));
    let client = standin.client();
    client.ensure_project(&config(&[("features.profiles", "true")])).unwrap();
    let new = NewInstance {
        name: "web",
        source: IMAGE,
        profiles: &["default"],
        config: &config(&[]),
        devices: &Devices::new(),
    };
    client.create_instance(&new).unwrap();
    let mut events = client.lifecycle_events().unwrap();

    let busy = Instant::now() + Duration::from_secs(2);
    while Instant::now() < busy {
        std::thread::park_timeout(busy.saturating_duration_since(Instant::now()));
    }
    client.change_state("web", StateChange::Start).unwrap();
    let soon = Instant::now() + Duration::from_secs(20);
    assert_eq!(events.next(soon).unwrap(), Some(heard("instance-started", Some("web"))));
    let pongs = standin.events().iter().filter(|seen| *seen == "pong events of koyo").count();
    assert!(pongs > 3, "the stand-in heard {pongs} pongs");
}
