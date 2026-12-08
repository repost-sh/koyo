//! Koyo's own exec: its argv run as it is, its streams apart, and its status; and every exec as
//! the container's `koyo`, in its folder, with Koyo's environment and none of it on a command
//! line.

use std::fs;
use std::io::Write as _;
use std::thread;

use koyo_place::{Config, Exec, Run, Shell};

use super::{config, in_terminal, read_to_end, strings, web};

#[test]
fn a_run_is_its_argv_as_it_is_its_streams_apart_and_its_status() {
    let web = web("place-run");
    let argv = strings(&["/bin/sh", "-c", "cat; echo to stderr >&2; exit 7"]);
    let environment = Config::new();
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let Run { mut stdin, stdout, stderr, process } = web.container.run(&exec).unwrap();
    let sent: Vec<u8> = (0..1_u32 << 20).map(|at| (at.wrapping_mul(7) % 256) as u8).collect();
    let stdout = thread::spawn(move || read_to_end(stdout));
    let stderr = thread::spawn(move || read_to_end(stderr));
    stdin.write_all(&sent).unwrap();
    drop(stdin);
    assert_eq!(stdout.join().unwrap(), sent);
    assert_eq!(stderr.join().unwrap(), b"to stderr\n");
    assert_eq!(process.wait(), Ok(7));
    assert_eq!(web.standin.execs().pop().unwrap().argv, argv);
}

#[test]
fn every_exec_runs_as_koyo_in_its_folder_with_koyos_environment_none_of_it_on_its_command_line() {
    let web = web("place-identity");
    let folder = format!("{}/src", web.checkout);
    fs::create_dir(&folder).unwrap();
    let environment = config(&[
        ("HOME", "/root"),
        ("USER", "root"),
        ("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat-secret"),
        ("KOYO_TOKEN", "kt-secret"),
    ]);
    let argv = strings(&["/bin/sh", "-c", r#"pwd; echo "$HOME $USER $LOGNAME $KOYO_TOKEN""#]);
    let exec = Exec { argv: &argv, cwd: &folder, environment: &environment };
    let expected = format!("{folder}\n{} koyo koyo kt-secret\n", web.layout.home);

    let Run { stdin, stdout, stderr, process } = web.container.run(&exec).unwrap();
    drop(stdin);
    assert_eq!(String::from_utf8(read_to_end(stdout)).unwrap(), expected);
    assert_eq!(read_to_end(stderr), b"");
    assert_eq!(process.wait(), Ok(0));
    for shell in [Shell::Login, Shell::Plain] {
        let (written, status) = in_terminal(&web, &exec, shell);
        assert_eq!((written.replace("\r\n", "\n"), status), (expected.clone(), 0), "{shell:?}");
    }

    let sent = config(&[
        ("HOME", &web.layout.home),
        ("USER", "koyo"),
        ("LOGNAME", "koyo"),
        ("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat-secret"),
        ("KOYO_TOKEN", "kt-secret"),
    ]);
    let execs = web.standin.execs();
    for exec in &execs {
        assert_eq!(exec.instance, "web");
        assert_eq!((exec.user, exec.group), (1000, 1000));
        assert_eq!(exec.cwd, folder);
        assert_eq!(exec.environment, sent);
    }
    assert_eq!(execs.len(), 3);
    web.standin.assert_nothing_in_argv(&["sk-ant-oat-secret", "kt-secret"]);
}
