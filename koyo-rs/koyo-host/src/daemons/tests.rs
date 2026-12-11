use std::path::Path;

use super::*;

const DATA: &str = "/data/koyo";
const KOYO: &str = "/opt/koyo/current/koyo";
const HOST: &str = "/opt/koyo/current/koyo-agent-host";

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
fn the_gateway_forwards_to_the_sockets_of_the_other_three_on_no_network_as_a_client_starts_it() {
    let daemon = Daemon::gateway_of(Path::new(DATA), Path::new(KOYO)).unwrap();
    let dir = DaemonDir::new("/data/koyo/gateway", "gateway");
    let arguments = [
        "gateway",
        "--service",
        "terminals=/data/koyo/term/daemon.sock",
        "--service",
        "chats=/data/koyo/agents/host.sock",
        "--service",
        "workspace=/data/koyo/workspace/workspace.sock",
    ];
    assert_eq!(daemon.dir(), &dir);
    let started = [&arguments[..], &["--network", "none"]].concat();
    assert_eq!(daemon.command(), command(&started));
    assert_eq!(daemon.job().unwrap(), job(&dir, KOYO, &arguments));
}

#[test]
fn the_workspace_service_is_told_its_terminal_daemon_its_agent_host_its_gateway_and_incus() {
    let incus = Path::new("/var/lib/incus/unix.socket");
    let daemon = Daemon::workspace_of(Path::new(DATA), Path::new(KOYO), incus).unwrap();
    let arguments = [
        "workspace",
        "--terminals",
        "/data/koyo/term/daemon.sock",
        "--agents",
        "/data/koyo/agents/host.sock",
        "--gateway",
        "/data/koyo/gateway",
        "--incus",
        "/var/lib/incus/unix.socket",
    ];
    assert_eq!(daemon.command(), command(&arguments));
}

#[test]
fn the_workspace_services_job_starts_once_the_terminal_daemon_says_it_is_ready() {
    let incus = Path::new("/var/lib/incus/unix.socket");
    let terminal = Daemon::terminal_of(Path::new(DATA), Path::new(KOYO));
    let workspace = Daemon::workspace_of(Path::new(DATA), Path::new(KOYO), incus).unwrap();
    let dir = DaemonDir::new("/data/koyo/term", "daemon");
    let notifying = job(&dir, KOYO, &["termd"]).notifying();
    assert_eq!(terminal.job().unwrap(), notifying);
    let arguments: Vec<&str> = workspace.arguments.iter().map(String::as_str).collect();
    let after = job(workspace.dir(), KOYO, &arguments).after(&notifying);
    assert_eq!(workspace.job().unwrap(), after);
}

#[test]
fn the_agent_hosts_job_is_the_command_it_starts_with_as_a_service_of_its_data_folder() {
    let host = AgentHost::of(Path::new(DATA), Path::new(HOST), Path::new(KOYO));
    let dir = DaemonDir::new("/data/koyo/agents", "host");
    assert_eq!(host.dir(), &dir);
    let started = client::host_command(Path::new(HOST), Path::new(KOYO), &dir);
    assert_eq!(started.get_program(), OsStr::new(HOST));
    assert_eq!(
        started.get_args().collect::<Vec<_>>(),
        [OsStr::new("--koyo"), OsStr::new(KOYO)]
    );
    let mut environment: Vec<(&str, &OsStr)> = (started.get_envs())
        .filter(|(name, _)| *name != "KOYO_DATA_DIR")
        .filter_map(|(name, value)| Some((name.to_str().unwrap(), value?)))
        .collect();
    environment.push(("KOYO_DATA_DIR", OsStr::new(DATA)));
    let arguments = ["--koyo", KOYO, "--service"];
    assert_eq!(
        host.job().unwrap(),
        Job::of(&dir, Path::new(HOST), &arguments, &environment).unwrap()
    );
}
