//! A program's environment as `koyo container exec` is handed it: a file of Koyo's user's
//! alone, which the command takes whole, once, and which leaves nothing behind.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use koyo_place::{Config, HOME, INCUS, Layout, Site, WORK};
use koyo_place::container_exec::{
    CWD, END, ENVIRONMENT, EXEC, Given, SUBCOMMAND, TERMINAL, command, take,
};

fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    drop(fs::remove_dir_all(&folder));
    fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn a_given_environment_is_taken_whole_once_and_leaves_nothing_behind() {
    let folder = folder("container-exec-given");
    let environment: Config = [
        ("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-koyo-test-token"),
        ("SPACED", "two words, 'quoted' = and \"more\"\nand a line"),
        ("EMPTY", ""),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect();
    let given = Given::write(&folder, &environment).unwrap();
    let mode = fs::metadata(given.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(take(given.path()).unwrap(), environment);
    assert!(!given.path().exists());
    assert_eq!(take(given.path()).unwrap_err().kind(), io::ErrorKind::NotFound);

    let left = Given::write(&folder, &Config::new()).unwrap();
    let path = left.path().to_path_buf();
    assert!(path.exists());
    drop(left);
    assert!(!path.exists());
}

#[test]
fn a_file_that_isnt_an_environment_is_refused_and_still_removed() {
    let folder = folder("container-exec-refused");
    for written in [&b"NAME\0"[..], b"=value\0", b"NAME=\xff\0"] {
        let path = folder.join("written");
        fs::write(&path, written).unwrap();
        assert_eq!(take(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(!path.exists());
    }
}

#[test]
fn the_command_names_the_file_and_nothing_of_what_it_holds() {
    let folder = folder("container-exec-command");
    let secret = ("TOKEN".to_owned(), "sk-ant-oat01-koyo-test-token".to_owned());
    let given = Given::write(&folder, &Config::from([secret])).unwrap();
    let path = given.path().to_string_lossy().into_owned();
    let program = ["sh".to_owned()];
    let site = Site {
        incus: "/i/incus.sock".into(),
        layout: Layout {
            work: "/w".to_owned(),
            home: "/h".to_owned(),
            doors: None,
        },
    };
    let argv = command(Path::new("/k/koyo"), &site, Path::new("/w/web"), true, Some(&given), program);
    let expected = [
        "/k/koyo", SUBCOMMAND, EXEC, INCUS, "/i/incus.sock", WORK, "/w", HOME, "/h", TERMINAL,
        ENVIRONMENT, &path, CWD, "/w/web", END, "sh",
    ];
    assert_eq!(argv, expected);
    assert!(!argv.iter().any(|word| word.contains("sk-ant")));
}
