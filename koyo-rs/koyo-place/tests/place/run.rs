//! Koyo's own exec: its argv run as it is, its streams apart, and its status; every exec as the
//! container's `koyo`, in its folder, with Koyo's environment and none of it on a command line,
//! Incus's request carrying none; and the file that gives it, `koyo`'s alone and gone before the
//! program runs, in a folder of `koyo`'s alone in the home that the exec makes when it isn't
//! there. And a program run from a login shell where Koyo runs, its output its own.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::thread;

use koyo_place::testing::ran;
use koyo_place::{Config, Exec, Run, Shell};

use super::{Web, config, given, in_terminal, placed, read_to_end, records, strings, web};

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
    let asked = web.standin.execs().pop().unwrap().argv;
    let step = strings(&["/bin/sh", "-c", &given(r#"exec "$@""#), "<given>"]);
    assert_eq!(placed(&web, asked), [&step[..], &argv[..]].concat());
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
    let execs = ran(&web.standin);
    for ran in &execs {
        assert_eq!(ran.exec.instance, "web");
        assert_eq!((ran.exec.user, ran.exec.group), (1000, 1000));
        assert_eq!(ran.exec.cwd, folder);
        assert_eq!(ran.exec.environment, Config::new());
        assert_eq!((&ran.program, &ran.environment), (&argv, &sent));
    }
    assert_eq!(execs.len(), 3);
    assert_eq!(records(&web), Vec::<String>::new());
    web.standin.assert_nothing_on_a_command_line(&["sk-ant-oat-secret", "kt-secret"]);
}

#[test]
fn the_environment_s_file_is_koyo_s_alone_named_after_nothing_and_gone_before_the_program_runs() {
    let web = web("place-given");
    let value = "it's \"a\" $HOME `x` \\ 'b'\nthe next line\n";
    let environment = config(&[("QUOTED", value), ("KOYO_TOKEN", "kt-secret")]);
    let argv = strings(&["/bin/sh", "-c", r#"printf '%s|' "$QUOTED"; ls -A "$0""#]);
    let argv = [argv, vec![web.layout.records()]].concat();
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let Run { stdin, stdout, stderr, process } = web.container.run(&exec).unwrap();
    drop(stdin);
    assert_eq!(String::from_utf8(read_to_end(stdout)).unwrap(), format!("{value}|"));
    assert_eq!(read_to_end(stderr), b"");
    assert_eq!(process.wait(), Ok(0));

    let given = ran(&web.standin).pop().unwrap().given.unwrap();
    let name = given.strip_prefix(&format!("{}/koyo-exec-", web.layout.records())).unwrap();
    assert!(name.len() == 16 && name.chars().all(|c| c.is_ascii_hexdigit()), "{given}");
    let push = (web.standin.changes().into_iter())
        .find(|request| request.method == "POST" && request.query("path") == Some(given.clone()))
        .unwrap();
    let owner = ["X-Incus-uid", "X-Incus-gid", "X-Incus-mode"].map(|name| push.header(name));
    assert_eq!(owner, [Some("1000"), Some("1000"), Some("0600")]);
    web.standin.assert_nothing_on_a_command_line(&["kt-secret", "the next line"]);
}

#[test]
fn a_name_the_shell_cant_set_fails_the_first_step_and_its_file_is_gone() {
    let web = web("place-given-name");
    let environment = config(&[("NOT-A-NAME", "kt-secret")]);
    let argv = strings(&["/bin/sh", "-c", "echo ran"]);
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let Run { stdin, stdout, stderr, process } = web.container.run(&exec).unwrap();
    drop(stdin);
    let stderr = thread::spawn(move || read_to_end(stderr));
    assert_eq!(read_to_end(stdout), b"");
    assert!(!stderr.join().unwrap().is_empty());
    assert_ne!(process.wait(), Ok(0));
    assert_eq!(records(&web), Vec::<String>::new());
}

#[test]
fn a_started_containers_records_folder_is_koyos_alone_and_an_exec_makes_none() {
    let web = web("place-records");
    let koyo = format!("{}/.koyo", web.layout.home);
    assert_eq!(web.layout.records(), format!("{koyo}/exec"));
    for folder in [&koyo, &web.layout.records()] {
        let mode = fs::metadata(folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{folder}");
    }
    let folders = |web: &Web| {
        let requests = web.standin.requests();
        let made = requests.iter().filter(|request| {
            request.method == "POST" && request.header("X-Incus-type") == Some("directory")
        });
        made.count()
    };
    let before = folders(&web);
    let environment = config(&[("KOYO_TOKEN", "kt-secret")]);
    let argv = strings(&["/bin/sh", "-c", r#"printf '%s' "$KOYO_TOKEN""#]);
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let Run { stdin, stdout, stderr, process } = web.container.run(&exec).unwrap();
    drop(stdin);
    assert_eq!(read_to_end(stdout), b"kt-secret");
    assert_eq!(read_to_end(stderr), b"");
    assert_eq!(process.wait(), Ok(0));
    assert_eq!(folders(&web), before);
    assert_eq!(records(&web), Vec::<String>::new());
}

#[test]
fn a_program_run_from_a_login_shell_here_prints_alone_what_its_profiles_say_going_aside() {
    let web = web("place-login-here");
    let home = &web.layout.home;
    fs::write(format!("{home}/.profile"), "echo loaded\n").unwrap();
    let argv = koyo_place::login_here(&["printf", "%s", "printed"]);
    let ran = std::process::Command::new(&argv[0]).args(&argv[1..]).env("HOME", home).output();
    let ran = ran.unwrap();
    assert_eq!((ran.stdout, ran.stderr), (b"printed".to_vec(), b"loaded\n".to_vec()));
}
