//! Each command against real gateways: on, off, a code, joining, the devices, removing one, and
//! what each says when it can't.

use std::cell::RefCell;
use std::fs::{File, TryLockError};
use std::net::TcpListener;
use std::path::PathBuf;
use std::rc::Rc;

use koyo_gateway_control::{
    DeviceId, Greeting, Hello as WireHello, JoinCode, Listening, Member, Release, WIRE, framing,
};
use koyo_daemon::service::Standing;
use koyo_gateway_control::update::Daemon as Kept;
use koyo_host::blocking::Blocking;
use koyo_host::remote::{NotJoined, State};

use super::terminals::{open, running};
use super::{Host, THIS};

const OFF: &str = "Remote access is off.";
const NOTE: &str = "Good for 5 minutes. The device that uses it can control Koyo on all your \
                    devices. So can everything running as you on it, agents included.";

#[test]
fn on_registers_the_four_jobs_says_where_the_gateway_listens_and_once_on_changes_nothing() {
    let alpha = Host::new("alpha");
    let said = alpha.said(&["on"]);
    assert_eq!(said, format!("On at {}.\n", alpha.address()));
    assert_eq!(alpha.registered(), 4);
    assert_eq!(alpha.manager.loaded().len(), 4);

    alpha.manager.ran();
    assert_eq!(alpha.said(&["on"]), said);
    let ran = alpha.manager.ran();
    let changes = [
        "bootstrap",
        "bootout",
        "kickstart -k",
        "enable",
        "restart",
        "disable",
    ];
    assert!(
        (ran.iter()).all(|command| !changes.iter().any(|change| command.starts_with(change))),
        "{ran:?}"
    );
    assert_eq!(alpha.registered(), 4);
}

/// A job registered as another release wrote it is registered again as this one writes it, as
/// a missing one is, and the others are left as they are.
#[test]
fn on_registers_again_a_job_another_release_wrote() {
    let alpha = Host::new("alpha");
    alpha.said(&["on"]);
    let workspace = alpha.daemons.job(Kept::Workspace).unwrap();
    let file = std::fs::read_dir(super::jobs_folder(&alpha.root.join("h")))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains(workspace.label()))
        .unwrap();
    let written = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, written.replace(super::PROGRAM, "/elsewhere/koyo")).unwrap();
    assert_eq!(workspace.standing(&alpha.manager).unwrap(), Standing::Stale);

    alpha.manager.ran();
    alpha.said(&["on"]);
    assert_eq!(workspace.standing(&alpha.manager).unwrap(), Standing::Current);
    let ran = alpha.manager.ran();
    let acts = ["bootout", "bootstrap", "enable", "restart"];
    let acted: Vec<&String> = (ran.iter())
        .filter(|command| acts.iter().any(|act| command.starts_with(act)))
        .collect();
    assert!(!acted.is_empty(), "{ran:?}");
    assert!(acted.iter().all(|command| command.contains(workspace.label())), "{ran:?}");
}

#[test]
fn on_gives_each_daemon_over_to_its_job_with_no_client_start_in_between() {
    let alpha = Host::new("alpha");
    alpha.own_gateway().connect().unwrap();
    let gateway = alpha.daemons.gateway_dir().daemon();
    let client = alpha.daemons.gateway().command();
    let root = alpha.root.clone();
    let came_between: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
    let came = Rc::clone(&came_between);
    alpha.manager.on_registering(move |dir| {
        let start = File::create(dir.start_lock()).unwrap();
        match start.try_lock() {
            Err(TryLockError::WouldBlock) => return,
            Err(TryLockError::Error(error)) => panic!("{error}"),
            Ok(()) => came.borrow_mut().push(dir.root().to_owned()),
        }
        if dir.socket() == gateway.socket() {
            let words: Vec<&str> = client.args.iter().map(String::as_str).collect();
            koyo_daemon::start(dir, super::program(&root, &words)).unwrap();
        }
    });

    let said = alpha.said(&["on"]);
    assert_eq!(*came_between.borrow(), Vec::<PathBuf>::new(), "a client started one meanwhile");
    assert_eq!(said, format!("On at {}.\n", alpha.address()));
}

#[cfg(target_os = "linux")]
#[test]
fn on_where_only_an_administrator_can_let_the_user_linger_is_on_and_says_so() {
    let alpha = Host::new("alpha");
    alpha
        .manager
        .lingering(koyo_daemon::service::fake::Linger::ByAdministrator);
    let (said, ran) = alpha.remote(&["on"]);
    assert_eq!(said, format!("On at {}.\n", alpha.address()));
    let id = std::process::Command::new("id")
        .arg("-un")
        .output()
        .unwrap();
    let user = String::from_utf8(id.stdout).unwrap().trim().to_owned();
    assert_eq!(
        ran,
        Ok(koyo_host::remote::Done::UntilLogout(format!(
            "Koyo can't keep running on alpha after you log out. An administrator can let it \
             with: sudo loginctl enable-linger {user}"
        )))
    );
    assert_eq!(alpha.registered(), 4);
    let asked = alpha.manager.ran();
    assert!(
        asked.contains(&"loginctl --no-ask-password enable-linger".to_owned()),
        "{asked:?}"
    );
}

#[test]
fn off_removes_the_jobs_and_stops_the_daemons_and_what_needs_it_on_says_so() {
    let alpha = Host::new("alpha");
    for words in [&["code"][..], &["devices"], &["remove", "alpha"]] {
        assert_eq!(alpha.refused(words), (String::new(), OFF.to_owned()));
    }
    alpha.said(&["on"]);
    assert_eq!(alpha.said(&["off"]), format!("{OFF}\n"));
    assert_eq!(alpha.registered(), 0);
    assert!(alpha.manager.loaded().is_empty());
    assert!(!alpha.gateway_listens());
    for words in [&["code"][..], &["devices"], &["remove", "alpha"]] {
        assert_eq!(alpha.refused(words), (String::new(), OFF.to_owned()));
    }
    assert_eq!(alpha.said(&["off"]), format!("{OFF}\n"));
}

#[test]
fn a_code_is_drawn_for_a_phone_and_written_for_a_person() {
    let alpha = Host::new("alpha");
    alpha.said(&["on"]);
    let said = alpha.said(&["code"]);
    let lines: Vec<&str> = said.lines().collect();
    let (_, words) = lines.split_at(lines.len() - 2);
    let code: JoinCode = words[0].parse().unwrap();
    assert_eq!(code.address, alpha.address());
    assert_eq!(words[1], NOTE);
}

#[test]
fn joining_turns_remote_access_on_first_and_both_list_the_other() {
    let alpha = Host::new("alpha");
    let beta = Host::new("beta");
    alpha.said(&["on"]);
    let said = beta.join(&alpha);
    assert_eq!(
        said,
        format!("On at {}.\nJoined. 2 devices.\n", beta.address())
    );
    assert_eq!(beta.registered(), 4);

    let beta_key = beta.device();
    alpha.until("beta connected", |members| connected(members, beta_key));
    assert_eq!(
        alpha.said(&["devices"]),
        format!("alpha  {THIS}\nbeta   Connected\n")
    );
    let alpha_key = alpha.device();
    beta.until("alpha connected", |members| connected(members, alpha_key));
    assert_eq!(
        beta.said(&["devices"]),
        format!("beta   {THIS}\nalpha  Connected\n")
    );

    beta.said(&["off"]);
    alpha.until("beta offline", |members| !connected(members, beta_key));
    assert_eq!(
        alpha.said(&["devices"]),
        format!("alpha  {THIS}\nbeta   Offline\n")
    );
}

#[test]
fn joining_again_says_it_was_one_of_the_devices_already() {
    let alpha = Host::new("alpha");
    let beta = Host::new("beta");
    alpha.said(&["on"]);
    beta.join(&alpha);
    assert_eq!(beta.join(&alpha), "Already one of your 2 devices.\n");
}

#[test]
fn a_device_removed_from_another_is_off_with_its_other_daemons_left_running_and_turns_on_again() {
    let alpha = Host::new("alpha");
    let beta = Host::new("beta");
    alpha.said(&["on"]);
    beta.join(&alpha);
    assert_eq!(
        alpha.said(&["remove", "beta"]),
        "Removed beta from your devices.\n"
    );
    assert_eq!(alpha.said(&["devices"]), format!("alpha  {THIS}\n"));
    assert_eq!(alpha.registered(), 4);

    beta.until_registered(3);
    assert!(!beta.gateway_listens());
    let gateway = beta.daemons.gateway_dir();
    assert!(!gateway.key().exists() && !gateway.pool().exists());
    assert!(koyo_daemon::connect(&beta.daemons.terminals().socket()).is_ok());
    assert_eq!(beta.refused(&["devices"]), (String::new(), OFF.to_owned()));

    let said = beta.said(&["on"]);
    assert_eq!(said, format!("On at {}.\n", beta.address()));
    assert_eq!(beta.registered(), 4);
    assert_eq!(beta.said(&["off"]), format!("{OFF}\n"));
    assert_eq!(beta.registered(), 0);
}

#[test]
fn removing_this_device_turns_its_remote_access_off() {
    let alpha = Host::new("alpha");
    let beta = Host::new("beta");
    alpha.said(&["on"]);
    beta.join(&alpha);
    assert_eq!(
        beta.said(&["remove", "beta"]),
        format!("Removed beta from your devices.\n{OFF}\n")
    );
    assert_eq!(beta.registered(), 0);
    assert!(!beta.gateway_listens());
    assert_eq!(alpha.registered(), 4);
}

#[test]
fn two_devices_of_one_name_are_told_apart_by_the_start_of_their_keys() {
    let alpha = Host::new("alpha");
    let twin = Host::new("alpha");
    alpha.said(&["on"]);
    twin.join(&alpha);
    let ours = alpha.device().to_string()[..8].to_owned();
    let theirs = twin.device().to_string()[..8].to_owned();
    let twin_key = twin.device();
    alpha.until("the twin connected", |members| connected(members, twin_key));
    assert_eq!(
        alpha.said(&["devices"]),
        format!("alpha ({ours})  {THIS}\nalpha ({theirs})  Connected\n")
    );
    let (said, why) = alpha.refused(&["remove", "alpha"]);
    assert_eq!(said, "");
    assert_eq!(
        why,
        "2 devices are called alpha. Name one by the start of its key, shown beside it by \
         koyo remote devices."
    );
    assert_eq!(
        alpha.said(&["remove", &theirs]),
        "Removed alpha from your devices.\n"
    );
    assert_eq!(alpha.said(&["devices"]), format!("alpha  {THIS}\n"));
}

#[test]
fn a_join_that_fails_says_why_in_plain_words() {
    let alpha = Host::new("alpha");
    let beta = Host::new("beta");
    alpha.said(&["on"]);
    let wrong = JoinCode {
        address: alpha.address(),
        secret: "0000 0000".parse().unwrap(),
    };
    let off = beta.access().join(wrong, true, Blocking::lent());
    assert_eq!(off, Err(NotJoined::Failed(OFF.to_owned())));
    let (address, _) = alpha.code();
    let (said, why) = beta.refused(&["join", &address, "0000", "0000"]);
    assert_eq!(said, format!("On at {}.\n", beta.address()));
    assert_eq!(why, "That code didn't work.");

    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (said, why) = beta.refused(&["join", &closed.to_string(), "4821 9937"]);
    assert_eq!(said, "");
    assert_eq!(why, format!("Can't reach {closed}."));

    let release = |text: &str| text.parse::<Release>().unwrap();
    for (wire, theirs, told) in [
        (WIRE + 1, "99.0", "Needs Koyo 99.0 or later.".to_owned()),
        (
            WIRE - 1,
            "0.0.1",
            format!("That device needs Koyo {} or later.", super::RELEASE),
        ),
    ] {
        let elsewhere = answering(Greeting {
            wire,
            release: release(theirs),
        });
        let (_, why) = beta.refused(&["join", &elsewhere.to_string(), "4821 9937"]);
        assert_eq!(why, told, "wire {wire}");
    }
    assert_eq!(beta.said(&["devices"]), format!("beta  {THIS}\n"));
}

#[test]
fn a_switch_that_would_end_terminals_names_them_and_waits_for_the_word() {
    let alpha = Host::new("alpha");
    let state = || alpha.access().state(Blocking::lent()).unwrap();
    assert_eq!(state(), State::Off);
    let terminals = alpha.daemons.terminals();
    super::terminals::start(&terminals, super::program(&alpha.root, &["termd"]));
    open(&terminals, "build", &alpha.home());
    let cwd = alpha.home();
    let names = |doing: &str, name: &str| {
        format!(
            "{doing} ends the terminals running here:\n  {name}  {}\nAdd --end-terminals to go \
             ahead.",
            cwd.display()
        )
    };

    assert_eq!(
        alpha.refused(&["on"]),
        (String::new(), names("Switching remote access on", "build"))
    );
    assert_eq!(alpha.registered(), 0);
    let said = alpha.said(&["on", "--end-terminals"]);
    assert_eq!(said, format!("On at {}.\n", alpha.address()));
    let State::On(status) = state() else {
        panic!("remote access isn't on");
    };
    assert_eq!(status.listening, Listening::At(vec![alpha.address()]));
    assert!(
        running(&terminals).is_empty(),
        "the terminal outlived the switch"
    );

    open(&terminals, "serve", &alpha.home());
    let removing = if cfg!(target_os = "macos") {
        "Removing this Mac"
    } else {
        "Removing this computer"
    };
    assert_eq!(
        alpha.refused(&["remove", "alpha"]),
        (String::new(), names(removing, "serve"))
    );
    assert_eq!(alpha.said(&["devices"]), format!("alpha  {THIS}\n"));
    assert_eq!(
        alpha.refused(&["off"]),
        (String::new(), names("Switching remote access off", "serve"))
    );
    assert_eq!(alpha.registered(), 4);
    assert_eq!(alpha.said(&["off", "--end-terminals"]), format!("{OFF}\n"));
    assert_eq!(alpha.registered(), 0);
    assert_eq!(state(), State::Off);
}

/// Whether `device` is among `members` and connected.
fn connected(members: &[Member], device: DeviceId) -> bool {
    (members.iter()).any(|member| member.device == device && member.connected)
}

/// A port on loopback that answers the first hello it's given with `greeting` alone, as a
/// gateway of another wire number does, and the address it's on.
fn answering(greeting: Greeting) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let _: WireHello = framing::read(&stream).unwrap();
        framing::write(&stream, &greeting).unwrap();
    });
    address
}
