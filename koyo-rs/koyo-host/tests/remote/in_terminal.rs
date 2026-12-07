//! A switch typed in a terminal it ends (`docs/remote.md` 7.4): this test runs itself again in a
//! terminal of the terminal daemon a client started, under a shell as a person's command runs,
//! and there turns remote access on, told it may end the terminals. Its own terminal ends under
//! it as the daemon stops, and the switch finishes all the same. It runs with a home of its own,
//! where this user's service manager keeps none of the host's jobs: the fake keeps them.

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use koyo_host::blocking::Blocking;
use koyo_host::remote::{Asked, Remote};
use koyo_term_control::{Naming, OpenRequest, Place, Program, RequestBody, Selector};

use super::terminals::{connection, running};
use super::{Host, RELEASE, WAIT};

/// Set for this test's run inside the terminal: the folder of the host it switches on.
const INSIDE: &str = "KOYO_REMOTE_TEST_INSIDE";
/// What the run inside the terminal leaves in the host's folder: how the switch went.
const SWITCHED: &str = "switched";
/// This test's name, which the run inside the terminal is asked for.
const NAME: &str = "in_terminal::a_switch_typed_in_a_terminal_it_ends_finishes";

#[test]
fn a_switch_typed_in_a_terminal_it_ends_finishes() {
    if let Some(root) = std::env::var_os(INSIDE) {
        switch_inside(Path::new(&root));
        return;
    }
    let alpha = Host::new("alpha");
    let terminals = alpha.daemons.terminals();
    super::terminals::start(&terminals, super::program(&alpha.root, &["termd"]));

    let this = std::env::current_exe().unwrap();
    let this = this.to_str().unwrap();
    let typed = [
        "-c",
        "\"$@\"; true",
        "sh",
        this,
        "--exact",
        NAME,
        "--nocapture",
    ];
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(alpha.home()),
    };
    let mut request = OpenRequest::new(
        place,
        Naming::Exactly("switch".into()),
        Program::Argv {
            program: "/bin/sh".into(),
            args: typed.iter().map(|word| (*word).to_owned()).collect(),
        },
    );
    let typing = alpha.root.join("c");
    for (name, value) in [
        (INSIDE, alpha.root.clone()),
        ("HOME", typing.clone()),
        ("XDG_CONFIG_HOME", typing.join(".config")),
    ] {
        request
            .env
            .insert(name.into(), value.to_string_lossy().into_owned());
    }
    let opened = connection(&terminals).request(RequestBody::Open(request));
    assert!(opened.is_ok(), "{opened:?}");

    let switched = alpha.root.join(SWITCHED);
    let until = Instant::now() + WAIT;
    while !switched.exists() {
        assert!(
            Instant::now() < until,
            "the switch typed in the terminal never finished"
        );
        std::thread::park_timeout(Duration::from_millis(50));
    }
    assert_eq!(std::fs::read_to_string(&switched).unwrap(), "Ok(Kept)");
    assert_eq!(alpha.registered(), 4);
    assert!(alpha.gateway_listens());
    assert!(
        running(&terminals).is_empty(),
        "the terminal outlived the switch"
    );
}

/// Inside the terminal: turns remote access on for the host in `root`, saying what it did on
/// the terminal, and leaves how it went in the host's folder.
fn switch_inside(root: &Path) {
    let (daemons, manager) = super::parts(root, "alpha");
    let on = Asked::On {
        end_terminals: true,
    };
    let ran = Remote::new(&daemons, &manager, RELEASE).run(on, &mut io::stdout(), Blocking::lent());
    let part = root.join("switched.part");
    std::fs::write(&part, format!("{ran:?}")).unwrap();
    std::fs::rename(part, root.join(SWITCHED)).unwrap();
}
