//! A worktree's container kept running (`docs/cloud.md` 3.2, 3.3, 3.5, 6.1, claim 12): started
//! again, its start sequence with it, after a stop behind Koyo's back, after **Restart
//! Container**, and after the server's boot, by the service that starts then, once its system
//! says it runs, a parked one left stopped; kept on after Incus restarts, which forgets its
//! system said so, once its system, asked, says it again; a start that failed said, and **Try
//! Again** after it; and the server copy's synced files written in as it starts and as they
//! change, the key spliced in by Koyo's program there.

use koyo_incus::StateChange;
use koyo_incus::testing::Exec;
use koyo_place::testing::ran;

use super::stubs::asks_to_say_ready;
use super::*;

/// The container of the worktree `fix-login`.
const NAME: &str = "monorepo-fix-login";

/// A server with the worktree `fix-login` made, its container running; its project, and the
/// worktree as it's listed.
fn made(test: &str) -> (Server, PathBuf, Worktree) {
    let server = Server::new(test);
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    let listed = server.until(&project, &made, running);
    (server, project, listed)
}

/// How many times `start` has run in the checkout, its services brought up just before each.
fn starts(server: &Server) -> usize {
    let started = fs::read_to_string(server.checkout(NAME).join("started")).unwrap();
    let lines: Vec<&str> = started.lines().collect();
    let starts: Vec<usize> = (lines.iter().enumerate())
        .filter_map(|(at, line)| (*line == "started").then_some(at))
        .collect();
    let after_services =
        |at: &usize| at.checked_sub(1).is_some_and(|before| lines[before] == "services");
    assert!(starts.iter().all(after_services), "{started}");
    starts.len()
}

/// What ran in the container since the first `before` execs, in order.
fn ran_since(server: &Server, before: usize) -> Vec<Exec> {
    (server.standin.execs().into_iter().skip(before))
        .filter(|exec| exec.instance == NAME)
        .collect()
}

/// Whether the container's start sequence ran for the start Incus last gave it.
fn ran_for_its_start(server: &Server) -> bool {
    let container = &server.model.instances(WORKTREES)[NAME];
    container.config.get("user.koyo.started") == container.last_used_at.as_ref()
}

#[test]
fn a_container_stopped_behind_koyo_s_back_is_started_and_runs_its_start_sequence_again() {
    let (server, project, made) = made("cloud-stopped");
    let before = server.model.instances(WORKTREES)[NAME].last_used_at.clone();
    server.gate(NAME, "start");

    server.standin.client().change_state(NAME, StateChange::ForceStop).unwrap();
    server.until(&project, &made, working(ContainerStep::Start));
    server.pass(&format!("{NAME}-start"));
    server.until(&project, &made, running);

    let container = &server.model.instances(WORKTREES)[NAME];
    assert_eq!(container.status, "Ready");
    assert_ne!(container.last_used_at, before);
    assert!(ran_for_its_start(&server));
    assert_eq!(starts(&server), 2);
}

/// Whether the process `pid` runs: it is there, and not dead and waiting to be reaped.
fn lives(pid: &str) -> bool {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"));
    stat.is_ok_and(|stat| stat.rsplit_once(") ").is_some_and(|(_, rest)| !rest.starts_with('Z')))
}

#[test]
fn what_start_leaves_running_runs_on_after_the_making_s_start_step_and_the_keeper_s() {
    let server = Server::new("cloud-serving");
    let yml = server.mac.join(".koyo/koyo.yml");
    let mut koyo_yml = fs::read_to_string(&yml).unwrap();
    koyo_yml.push_str("  sleep 300 </dev/null >/dev/null 2>&1 &\n  echo $! >> \"$HOME/serving\"\n");
    fs::write(&yml, koyo_yml).unwrap();
    git(&server.mac, &["commit", "--quiet", "-am", "start leaves a service running"]);
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    let made = server.until(&project, &made, running);
    server.gate(NAME, "start");

    server.standin.client().change_state(NAME, StateChange::ForceStop).unwrap();
    server.until(&project, &made, working(ContainerStep::Start));
    server.pass(&format!("{NAME}-start"));
    server.until(&project, &made, running);

    let serving = fs::read_to_string(Path::new(&server.layout.home).join("serving")).unwrap();
    let services: Vec<&str> = serving.lines().collect();
    let alive: Vec<bool> = services.iter().map(|pid| lives(pid)).collect();
    for pid in &services {
        drop(Command::new("kill").arg(pid).status());
    }
    assert_eq!(alive, [true, true], "the services {services:?}");
}

#[test]
fn restart_container_stops_and_starts_it_and_a_start_that_fails_is_tried_again() {
    let (server, project, made) = made("cloud-restart");
    server.gate(NAME, "start");

    server.client.restart_container(&project, &made.id).unwrap();
    server.until(&project, &made, working(ContainerStep::Start));
    let again = server.client.restart_container(&project, &made.id).unwrap_err();
    assert_eq!(again.to_string(), "Its container is starting.");
    let fail = server.root.join(format!("fail-start-{NAME}"));
    fs::write(&fail, "").unwrap();
    server.pass(&format!("{NAME}-start"));
    let failed = server.until(&project, &made, |worktree| {
        matches!(worktree.container, Some(ContainerState::Failed { .. }))
    });
    let detail = "start exited with 1".to_owned();
    let step = ContainerStep::Start;
    assert_eq!(failed.container, Some(ContainerState::Failed { step, detail }));
    let state = format!("/1.0/instances/{NAME}/state");
    let changes: Vec<Value> = (server.standin.changes().into_iter())
        .filter(|request| request.method == "PUT" && request.path() == state)
        .map(|request| request.json())
        .collect();
    let restarted = &changes[changes.len() - 2..];
    assert_eq!(restarted[0], json!({ "action": "stop", "timeout": 30, "force": false }));
    assert_eq!(restarted[1], json!({ "action": "start" }));

    fs::remove_file(&fail).unwrap();
    server.client.try_container_again(&project, &made.id).unwrap();
    server.until(&project, &made, working(ContainerStep::Start));
    server.pass(&format!("{NAME}-start"));
    server.until(&project, &made, running);
    assert!(ran_for_its_start(&server));
    assert_eq!(starts(&server), 2);
}

#[test]
fn after_the_server_s_boot_the_new_service_runs_each_start_and_leaves_a_parked_one_stopped() {
    let (mut server, project, made) = made("cloud-boot");
    let parked = "monorepo-parked";
    let config = Config::from([
        ("boot.autostart".to_owned(), "false".to_owned()),
        ("user.koyo.project".to_owned(), format!("minted:{PROJECT_ID}")),
        ("user.koyo.worktree".to_owned(), "parked".to_owned()),
        ("volatile.last_state.power".to_owned(), "RUNNING".to_owned()),
    ]);
    let parked_container = Container {
        status: "Running".to_owned(),
        config,
        last_used_at: Some("2026-12-08T18:00:00Z".to_owned()),
        ..stopped(Vec::new())
    };
    server.model.add_instance(WORKTREES, parked, parked_container);
    server.gate(NAME, "start");

    server.service.stop();
    server.model.hold_ready(WORKTREES, NAME);
    server.model.reboot();
    let before = server.standin.execs().len();
    let heard = server.standin.events().len();
    server.start_again();
    server.standin.wait_for_since("exited 1", heard);
    assert_eq!(server.model.instances(WORKTREES)[NAME].status, "Running");
    server.model.release_ready(WORKTREES, NAME);
    server.until(&project, &made, working(ContainerStep::Start));
    server.pass(&format!("{NAME}-start"));
    server.until(&project, &made, running);

    assert!(ran_for_its_start(&server));
    assert_eq!(starts(&server), 2);
    assert_eq!(server.model.instances(WORKTREES)[parked].status, "Stopped");
    let ran = ran_since(&server, before);
    let (asked, waited) = (asks_to_say_ready(&ran[0].argv), waits_for_up(&ran[1].argv));
    assert!(asked && waited, "{NAME} ran {ran:?} before it was up");
    let since = &server.standin.execs()[before..];
    assert!(since.iter().all(|exec| exec.instance != parked), "{since:?}");
    for (name, environment) in server.model.instances(ENVIRONMENTS) {
        assert_eq!(environment.status, "Stopped", "{name}");
    }
}

#[test]
fn after_incus_restarts_the_container_s_system_asked_says_it_runs_again_and_it_s_kept_on() {
    let server = Server::new("cloud-incus-restart");
    server.gate(NAME, "watch");
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    server.until(&project, &made, running);
    server.pass(&format!("{NAME}-watch"));
    let before = server.standin.execs().len();
    let heard = server.standin.events().len();

    server.model.restart();
    server.standin.wait_for_since(&format!("instance-ready of {WORKTREES}/{NAME}"), heard);
    let as_root = |server: &Server| -> Vec<Exec> {
        (ran_since(server, before).into_iter()).filter(|exec| exec.user == 0).collect()
    };
    let asked = as_root(&server);
    let first = asked.first().map(|exec| &exec.argv[..]);
    assert!(first.is_some_and(asks_to_say_ready), "its system was never asked: {asked:?}");
    server.pass(&format!("{NAME}-watch"));
    let ran = as_root(&server);
    assert!(ran.len() == 2 && waits_for_up(&ran[1].argv), "{ran:?}");
    assert_eq!(server.model.instances(WORKTREES)[NAME].status, "Ready");
    assert_eq!(starts(&server), 1);
}

#[test]
fn the_server_copy_s_synced_files_reach_the_container_as_it_starts_and_as_they_change() {
    let server = Server::new("cloud-synced");
    let copies = server.data.join("harnesses/.claude");
    fs::create_dir_all(&copies).unwrap();
    let token = "TOKEN=mcp-secret-5521";
    let config = |name: &str| {
        json!({ "mcpServers": { name: { "command": "x", "args": [token] } }, "userID": "never" })
    };
    fs::write(copies.join("CLAUDE.md"), "one\n").unwrap();
    fs::write(copies.join(".claude.json"), config("a").to_string()).unwrap();
    server.fifo("splice");

    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    server.pass("splice");
    server.until(&project, &made, running);
    let home = Path::new(&server.layout.home);
    assert_eq!(fs::read_to_string(home.join(".claude/CLAUDE.md")).unwrap(), "one\n");
    let spliced = |server: &Server| fs::read_to_string(server.root.join("splices")).unwrap();
    let said = |name: &str| format!("claude/mcpServers {}\n", config(name)["mcpServers"]);
    assert_eq!(spliced(&server), said("a"));
    let splice = (ran(&server.standin).into_iter())
        .find(|ran| ran.program.get(1).map(String::as_str) == Some("splice"))
        .unwrap();
    assert_eq!(splice.program[2..], ["claude/mcpServers"]);
    let claude = format!("{}/.claude", server.layout.home);
    assert_eq!(splice.environment.get("CLAUDE_CONFIG_DIR"), Some(&claude));

    fs::write(copies.join("CLAUDE.md"), "two\n").unwrap();
    fs::write(copies.join(".claude.json"), config("b").to_string()).unwrap();
    server.pass("splice");
    assert_eq!(fs::read_to_string(home.join(".claude/CLAUDE.md")).unwrap(), "two\n");
    assert!(spliced(&server).ends_with(&said("b")), "{}", spliced(&server));
    server.standin.assert_nothing_on_a_command_line(&[token]);
}
