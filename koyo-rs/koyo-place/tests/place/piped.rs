//! A piped exec that can be signalled: a login shell whose profile's output goes to the
//! program's error output, so its output carries the program's alone, or none.

use std::thread;

use koyo_incus::testing;
use koyo_place::{Config, Exec, Piped, Shell};

use super::signals::GROUP;
use super::{Web, config, read_to_end, strings, web};

const RECORD: &str = r#"echo $$ >"$0" && exec "$@""#;
const RECORD_PROFILE_ASIDE: &str = r#"echo $$ >"$0" && exec "$@" 3>&1 1>&2"#;
const LOGIN_PROFILE_ASIDE: &str = r#"exec 1>&3 3>&-; exec "$@""#;

/// Starts `argv` piped in `web`, in `shell`, its input closed: its output, error output and
/// status.
fn start(web: &Web, argv: &[&str], environment: &Config, shell: Shell) -> (String, String, i32) {
    let argv = strings(argv);
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment };
    let Piped { stdin, stdout, stderr, running } = web.container.start(&exec, shell).unwrap();
    drop(stdin);
    let stderr = thread::spawn(move || read_to_end(stderr));
    let stdout = String::from_utf8(read_to_end(stdout)).unwrap();
    let stderr = String::from_utf8(stderr.join().unwrap()).unwrap();
    (stdout, stderr, running.wait().unwrap())
}

/// The last program started, after which its group was sent TERM.
fn last_started(web: &Web) -> testing::Exec {
    let mut execs = web.standin.execs();
    let ended = execs.pop().unwrap();
    let started = execs.pop().unwrap();
    assert_eq!(ended.argv, strings(&["/bin/sh", "-c", GROUP, "TERM", &started.argv[5]]));
    started
}

/// The argv the last program was started with, its pid record's path in the layout's records
/// folder.
fn last_argv(web: &Web) -> Vec<String> {
    let mut argv = last_started(web).argv;
    let record = format!("{}/koyo-exec-", web.layout.records);
    assert!(argv[5].starts_with(&record), "{argv:?}");
    "<record>".clone_into(&mut argv[5]);
    argv
}

#[test]
fn a_piped_login_exec_sends_the_profiles_output_to_stderr_and_a_plain_one_reads_no_profile() {
    let web = web("place-piped-login");
    let profile = "echo from the profile; echo profile error >&2\n";
    let path = format!("{}/.profile", web.layout.home);
    web.container.write(&path, profile.as_bytes(), 0o644).unwrap();
    let environment = config(&[("KOYO_TOKEN", "kt-secret")]);
    let program = ["/bin/sh", "-c", r#"echo "program $KOYO_TOKEN"; echo program error >&2"#];

    let login = start(&web, &program, &environment, Shell::Login);
    let profiled = "from the profile\nprofile error\nprogram error\n";
    assert_eq!(login, ("program kt-secret\n".to_owned(), profiled.to_owned(), 0));
    let shell = ["/bin/bash", "-l", "-c", LOGIN_PROFILE_ASIDE, "bash"];
    let recorder = ["/usr/bin/setsid", "-w", "/bin/sh", "-c", RECORD_PROFILE_ASIDE, "<record>"];
    assert_eq!(last_argv(&web), strings(&[&recorder[..], &shell[..], &program[..]].concat()));

    let plain = start(&web, &program, &environment, Shell::Plain);
    assert_eq!(plain, ("program kt-secret\n".to_owned(), "program error\n".to_owned(), 0));
    let recorder = ["/usr/bin/setsid", "-w", "/bin/sh", "-c", RECORD, "<record>"];
    assert_eq!(last_argv(&web), strings(&[&recorder[..], &program[..]].concat()));

    let exec = last_started(&web);
    assert_eq!((exec.user, exec.group), (1000, 1000));
    assert_eq!(exec.cwd, web.checkout);
    web.standin.assert_nothing_in_argv(&["kt-secret"]);
}
