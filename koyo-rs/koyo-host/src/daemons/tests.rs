use std::path::Path;

use super::*;

const DATA: &str = "/data/koyo";
const KOYO: &str = "/opt/koyo/current/koyo";
const HOST: &str = "/opt/koyo/current/koyo-agent-host";

/// Where a test's containers are: a stand-in Incus and folders of its own.
fn site() -> Site {
    Site {
        incus: "/t/incus.sock".into(),
        layout: koyo_place::Layout {
            work: "/t/work".to_owned(),
            home: "/t/home".to_owned(),
        },
    }
}

/// The words that tell a daemon [`site`].
const SITE: [&str; 6] = ["--incus", "/t/incus.sock", "--work", "/t/work", "--home", "/t/home"];

fn command(arguments: &[&str]) -> DaemonCommand {
    DaemonCommand {
        program: KOYO.into(),
        args: arguments.iter().map(|word| (*word).to_owned()).collect(),
    }
}

/// The job of the daemon in `dir` that `program` runs with `arguments`, told its data folder.
fn job(dir: &DaemonDir, program: &str, arguments: &[&str]) -> Job {
    let environment = [("KOYO_DATA_DIR", OsStr::new(DATA))];
    Job::of(dir, Path::new(program), arguments, &environment).unwrap()
}

#[test]
fn the_gateway_passes_calls_to_the_other_threes_forwarded_sockets_as_a_client_starts_it() {
    let daemon = Daemon::gateway_of(Path::new(DATA), Path::new(KOYO), Machine::Server).unwrap();
    let dir = DaemonDir::new("/data/koyo/gateway", "gateway");
    let arguments = [
        "gateway",
        "--forward",
        "koyo.term.v1=/data/koyo/term/daemon.forwarded.sock",
        "--forward",
        "koyo.chat.v1=/data/koyo/agents/host.forwarded.sock",
        "--forward",
        "koyo.workspace.v1=/data/koyo/workspace/workspace.forwarded.sock",
    ];
    assert_eq!(daemon.dir(), &dir);
    let started = [&arguments[..], &["--network", "none"]].concat();
    assert_eq!(daemon.command(), command(&started));
    assert_eq!(daemon.job().unwrap(), job(&dir, KOYO, &arguments));
}

#[test]
fn a_macs_gateway_passes_the_devices_calls_to_the_apps_forwarded_socket_too() {
    let mac = Daemon::gateway_of(Path::new(DATA), Path::new(KOYO), Machine::Mac).unwrap();
    let server = Daemon::gateway_of(Path::new(DATA), Path::new(KOYO), Machine::Server).unwrap();
    let app = [
        "--forward",
        "koyo.app.v1=/data/koyo/control/koyo-control.forwarded.sock",
    ]
    .map(str::to_owned);
    let words = server.command().args;
    let (told, started) = words.split_at(words.len() - 2);
    assert_eq!(mac.command().args, [told, &app, started].concat());
}

#[test]
fn the_workspace_service_is_told_its_terminal_daemon_its_agent_host_its_gateway_and_incus() {
    let daemon = Daemon::workspace_of(Path::new(DATA), Path::new(KOYO), &site()).unwrap();
    let arguments = [
        "workspace",
        "--terminals",
        "/data/koyo/term/daemon.sock",
        "--agents",
        "/data/koyo/agents/host.sock",
        "--gateway",
        "/data/koyo/gateway",
        "--incus",
        "/t/incus.sock",
    ];
    assert_eq!(daemon.command(), command(&arguments));
}

#[test]
fn the_terminal_daemon_is_told_its_containers_and_the_workspace_service_starts_after_it() {
    let terminal = Daemon::terminal_of(Path::new(DATA), Path::new(KOYO), &site()).unwrap();
    let workspace = Daemon::workspace_of(Path::new(DATA), Path::new(KOYO), &site()).unwrap();
    let dir = DaemonDir::new("/data/koyo/term", "daemon");
    let arguments = [&["termd"][..], &SITE].concat();
    assert_eq!(terminal.command(), command(&arguments));
    let notifying = job(&dir, KOYO, &arguments).notifying();
    assert_eq!(terminal.job().unwrap(), notifying);
    let arguments: Vec<&str> = workspace.arguments.iter().map(String::as_str).collect();
    let after = job(workspace.dir(), KOYO, &arguments).after(&notifying);
    assert_eq!(workspace.job().unwrap(), after);
}

#[test]
fn the_agent_hosts_job_is_the_command_it_starts_with_told_its_containers_as_a_service() {
    let host = AgentHost::of(Path::new(DATA), Path::new(HOST), Path::new(KOYO), &site()).unwrap();
    let dir = DaemonDir::new("/data/koyo/agents", "host");
    assert_eq!(host.dir(), &dir);
    let started = client::host_command(Path::new(HOST), Path::new(KOYO), &host.places, &dir);
    assert_eq!(started.get_program(), OsStr::new(HOST));
    let told = [&["--koyo", KOYO][..], &SITE].concat();
    let args: Vec<&OsStr> = told.iter().map(OsStr::new).collect();
    assert_eq!(started.get_args().collect::<Vec<_>>(), args);
    let mut environment: Vec<(&str, &OsStr)> = (started.get_envs())
        .filter(|(name, _)| *name != "KOYO_DATA_DIR")
        .filter_map(|(name, value)| Some((name.to_str().unwrap(), value?)))
        .collect();
    environment.push(("KOYO_DATA_DIR", OsStr::new(DATA)));
    let arguments = [&told[..], &["--service"]].concat();
    assert_eq!(
        host.job().unwrap(),
        Job::of(&dir, Path::new(HOST), &arguments, &environment).unwrap()
    );
}
