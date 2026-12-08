//! The model of Incus's objects, through the client: what it keeps, what it refuses as Incus
//! does, and the programs its execs run.

use std::io::Read as _;

use koyo_incus::testing::{Model, Program, Standin};
use koyo_incus::{Client, Command, Devices, NewInstance, Resources, Source, StateChange};

use super::config;

const MACHINE: Resources = Resources {
    cores: 4,
    memory: 8 << 30,
};

fn command(argv: &[&str]) -> Command {
    Command {
        argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
        environment: config(&[]),
        user: 0,
        group: 0,
        cwd: "/root".to_owned(),
    }
}

#[test]
fn the_model_keeps_what_it_makes_and_refuses_what_incus_refuses() {
    let model = Model::new("6.0.4", MACHINE, |exec| match exec.argv[0].as_str() {
        "say" => Program::Exits { status: 4, stdout: b"said\n".to_vec(), stderr: Vec::new() },
        _ => Program::exits(0),
    });
    let standin = Standin::start("model", model.route()).unwrap();
    let client = Client::new(&standin.socket, "work");
    assert_eq!(client.server().unwrap().version.as_deref(), Some("6.0.4"));
    assert_eq!(client.resources().unwrap(), MACHINE);

    client.ensure_project(&config(&[("features.profiles", "true")])).unwrap();
    assert_eq!(model.profile("work", "default"), Some((config(&[]), Devices::new())));
    let image = Source::Image { server: "https://images.linuxcontainers.org", protocol: "simplestreams", alias: "debian/13" };
    let none = config(&[]);
    let new = |profiles| NewInstance { name: "box", source: image, profiles, config: &none };
    let refused = client.create_instance(&new(&["koyo"])).unwrap_err();
    assert_eq!(refused.to_string(), "create instance box: Requested profile doesn't exist");
    client.create_instance(&new(&["default"])).unwrap();
    assert!(client.create_instance(&new(&["default"])).is_err());

    let stopped = client.exec("box", &command(&["say"])).err().unwrap();
    assert_eq!(stopped.to_string(), "exec say in instance box: Instance is not running");
    client.change_state("box", StateChange::Start).unwrap();
    let mut said = client.exec("box", &command(&["say"])).unwrap();
    let mut output = String::new();
    said.stdout.read_to_string(&mut output).unwrap();
    assert_eq!((output.as_str(), said.process.wait()), ("said\n", Ok(4)));

    assert!(client.delete_instance("box").unwrap_err().to_string().ends_with("Instance is running"));
    client.change_state("box", StateChange::ForceStop).unwrap();
    client.create_snapshot("box", "ready").unwrap();
    assert_eq!(model.instances("work")["box"].snapshots, ["ready"]);
    client.delete_instance("box").unwrap();
    assert!(model.instances("work").is_empty());
    assert!(client.instance("box").unwrap_err().is_not_found());
}
