use std::collections::BTreeMap;
use std::fs;

use koyo_daemon::harnesses::Copies;
use koyo_gateway_control::as_host::AsHost;
use koyo_gateway_control::start::StartEnvironment;
use koyo_gateway_control::{DeviceId, GatewayDir};
use koyo_incus::testing::Standin;
use koyo_place::{Layout, Place, Places, container_exec, testing};
use koyo_term_control::{Account, CliChat, Handle, Program, Size, WorktreeRef};

use super::*;
use crate::host::tests::stub_shell;
use crate::session::pty::tests::{printed, read_until};
use crate::session::pty::{self, Start};

/// The token the gateway gives a program started now, and what the terminal is opened with.
const TOKEN: &str = "sk-ant-oat01-contained";
const ASKED: &str = "asked-for-value";

/// What `koyo` prints of how it was started: its arguments, its folder and its environment.
const KOYO: &str = r#"printf 'argv:%s\n' "$@"; echo "cwd:$(pwd -P)"; echo env:; /usr/bin/env; echo end-of-koyo"#;

/// What the stub's own shell adds to the environment it's given, which isn't Koyo's.
const OF_THE_STUB: [&str; 3] = ["PWD", "SHLVL", "_"];

/// A server for a test: a stand-in Incus whose container `web` is the folder `<work>/web` of a
/// layout in the test's scratch, and a host of it whose `koyo` prints how it was started, whose
/// login shell has a `PATH` and `HOME` of its own, whose gateway gives a program started now
/// its token, and which is a host of Koyo's copies.
struct Server {
    standin: Standin,
    layout: Layout,
    host: Host,
    data: String,
    checkout: String,
}

fn server(name: &str) -> Server {
    let standin = Standin::here(name).unwrap();
    let root = standin.socket.with_file_name("layout");
    fs::create_dir(&root).unwrap();
    let root = fs::canonicalize(root).unwrap();
    let folder = |name: &str| {
        let folder = root.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder.into_os_string().into_string().unwrap()
    };
    let layout = Layout {
        work: folder("work"),
        home: folder("home"),
        doors: None,
    };
    let (data, checkout) = (folder("data"), folder("work/web"));
    let gateway = GatewayDir::in_data(Path::new(&data));
    fs::create_dir_all(gateway.root()).unwrap();
    StartEnvironment::new(Some(("ana@example.com", TOKEN))).save(&gateway).unwrap();
    let copies = Copies::in_data(Path::new(&data)).given();
    let as_host = AsHost {
        main: DeviceId::from_bytes([7; 32]),
        given: copies,
    };
    AsHost::save(&gateway, Some(&as_host)).unwrap();
    let koyo = stub_shell("koyo-contained", KOYO);
    let login = "printf 'PATH=/usr/bin:/bin:/login/bin\\0HOME=/home/me\\0'";
    let shell = stub_shell("login", login);
    let places = Places::new(standin.client(), layout.clone());
    if let Place::Container(container) = places.of(Path::new(&checkout)) {
        container.make_records().unwrap();
    }
    let host = Host::new("0", koyo, (PathBuf::from(&data), PathBuf::from(folder("term"))), shell, places);
    Server {
        standin,
        layout,
        host,
        data,
        checkout,
    }
}

/// The words that tell a program where `server`'s containers are: its stand-in and its layout.
fn site(server: &Server) -> Vec<String> {
    let incus = server.standin.socket.to_string_lossy().into_owned();
    let (work, home) = (server.layout.work.clone(), server.layout.home.clone());
    ["--incus".to_owned(), incus, "--work".to_owned(), work, "--home".to_owned(), home].to_vec()
}

/// How `koyo` was started here: its words, the file of its program's environment it is named
/// written `<given>`; its folder; its own environment; and what that file holds.
#[derive(Debug)]
struct Started {
    argv: Vec<String>,
    cwd: String,
    env: BTreeMap<String, String>,
    given: BTreeMap<String, String>,
}

/// Spawns `start` on `host`, and reads how its `koyo` was started.
fn started(start: &Start<'_>, host: &Host) -> Started {
    let command = pty::command(start, host).unwrap();
    let mut spawned = pty::open(command, Size::cells(80, 24), &Handle("term_test".into()), "term-test-write".into()).unwrap();
    let printed = printed(&mut spawned);
    let mut seen = Vec::new();
    let ended = read_until(&printed, &mut seen, |text| text.contains("end-of-koyo"));
    let _ = spawned.child.wait();
    let seen = String::from_utf8_lossy(&seen).replace('\r', "");
    assert!(ended, "{seen}");
    let mut started = Started {
        argv: Vec::new(),
        cwd: String::new(),
        env: BTreeMap::new(),
        given: BTreeMap::new(),
    };
    let (said, env) = seen.split_once("env:\n").unwrap();
    for line in said.lines() {
        match line.split_once(':') {
            Some(("argv", arg)) => started.argv.push(arg.to_owned()),
            Some(("cwd", cwd)) => started.cwd = cwd.to_owned(),
            _ => {}
        }
    }
    let env = env.lines().take_while(|line| *line != "end-of-koyo");
    let env = env.filter_map(|line| line.split_once('='));
    let env = env.filter(|(key, _)| !OF_THE_STUB.contains(key));
    started.env = (env.map(|(key, value)| (key.to_owned(), value.to_owned()))).collect();
    let named = started.argv.iter().position(|word| word == container_exec::ENVIRONMENT);
    if let Some(file) = named.map(|at| at + 1) {
        let path = std::mem::replace(&mut started.argv[file], "<given>".to_owned());
        started.given = container_exec::take(Path::new(&path)).unwrap();
    }
    started
}

fn start<'a>(server: &'a Server, handle: &'a Handle, command: &'a [String]) -> Start<'a> {
    Start {
        handle,
        worktree: None,
        command,
        chat: None,
        cwd: Path::new(&server.checkout),
        runs_in: Path::new(&server.checkout),
        env: &EMPTY,
        account: Account::InUse,
        dark: None,
    }
}

static EMPTY: BTreeMap<String, String> = BTreeMap::new();

/// What every program of `server`'s container is given, over what it was opened with,
/// `asked`: Koyo's own alone, its terminal's resources and its shell the container's.
fn koyos(server: &Server, handle: &Handle, asked: &[(&str, &str)]) -> BTreeMap<String, String> {
    let terminal = format!("{}/.koyo/terminal", server.layout.home);
    let mut env = BTreeMap::from([
        ("SHELL", "/bin/bash".to_owned()),
        ("TERM", koyo_term_engine::TERM.to_owned()),
        ("TERMINFO", format!("{terminal}/terminfo")),
        ("GHOSTTY_RESOURCES_DIR", format!("{terminal}/resources")),
        ("COLORTERM", "truecolor".to_owned()),
        ("FORCE_HYPERLINK", "1".to_owned()),
        ("TERM_PROGRAM", "Koyo".to_owned()),
        ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION").to_owned()),
        ("KOYO_TERMINAL", handle.as_str().to_owned()),
        ("KOYO_WORKTREE", server.checkout.clone()),
        ("CLAUDE_CODE_OAUTH_TOKEN", TOKEN.to_owned()),
    ]);
    env.extend(asked.iter().map(|(key, value)| (*key, (*value).to_owned())));
    (env.into_iter()).map(|(key, value)| (key.to_owned(), value)).collect()
}

/// A terminal's shell and a chat's CLI in a container run from the data folder here with Koyo's
/// environment alone: none of the server's login environment or of its copies, the token as a
/// variable, and no value of the environment on the command line. The shell runs through
/// `koyo container exec`, which starts with no environment and is named the file of the
/// shell's; the chat's `koyo cli-chat run` reaches the container itself, and starts with it.
#[test]
fn a_containers_shell_and_chat_start_here_with_koyos_environment_alone() {
    let server = server("termd-contained");
    let handle = Handle("term_contained".into());
    let chat = CliChat {
        provider: "claude".into(),
        id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
    };
    let cwd = format!("{}/src", server.checkout);
    let at = server.host.places.of(Path::new(&cwd));
    let (chats, _) = server
        .host
        .command(Program::Chat(chat.clone()), &at, Path::new(&cwd));
    let asked = [("ASKED_FOR", ASKED), ("KOYO_SHELL_INTEGRATION", "off")];
    let env: BTreeMap<String, String> = (asked.iter())
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    let worktree = WorktreeRef {
        path: PathBuf::from(&server.checkout),
        repo_main: PathBuf::from(&server.checkout),
        branch: None,
    };
    let site = site(&server);
    let site: Vec<&str> = site.iter().map(String::as_str).collect();
    let told = ["--terminal", "--environment", "<given>", "--cwd", &cwd, "--"];
    let helper = [&["container", "exec"][..], &site, &told].concat();
    let (id, data) = (chat.id.as_str(), server.data.as_str());
    let cli_chat = ["cli-chat", "run", "claude", id, "--data-dir", data, "--cwd", cwd.as_str()];
    let cli_chat = [&cli_chat[..], &site].concat();
    let cases: [(&[String], Option<&CliChat>, Vec<&str>); 2] = [
        (&[], None, [&helper[..], &["/bin/bash"]].concat()),
        (&chats, Some(&chat), cli_chat),
    ];
    for (command, of, argv) in cases {
        let start = Start {
            worktree: Some(&worktree),
            chat: of,
            cwd: Path::new(&cwd),
            env: &env,
            ..start(&server, &handle, command)
        };
        let started = started(&start, &server.host);
        assert_eq!(started.argv, argv);
        assert_eq!(started.cwd, server.data);
        let koyos = koyos(&server, &handle, &asked);
        if of.is_some() {
            assert_eq!((started.env, started.given), (koyos, BTreeMap::new()));
        } else {
            let own: Vec<&str> = started.env.keys().map(String::as_str).collect();
            assert_eq!(own, ["SHELL"], "the helper starts with nothing but the PTY's own");
            assert_eq!(started.given, koyos);
        }
        for value in [TOKEN, ASKED] {
            let carried = started.argv.iter().any(|arg| arg.contains(value));
            assert!(!carried, "{value} is on the command line {:?}", started.argv);
        }
    }
}

/// Whether the container's bash takes Ghostty's script, the container says: its bash's version,
/// asked there as Koyo's own exec, and the script there, read through Incus. A bash given it
/// starts in POSIX mode with the container's script and its history in the container's home.
#[test]
fn the_container_says_whether_its_bash_takes_ghosttys_script() {
    let server = server("termd-contained-bash");
    let handle = Handle("term_contained_bash".into());
    let bash = stub_shell("bash", "echo 'GNU bash, version 5.2.37(1)-release'");
    let bash = bash.into_os_string().into_string().unwrap();
    let scripts = format!(
        "{}/.koyo/terminal/resources/shell-integration/bash",
        server.layout.home
    );
    let script = format!("{scripts}/ghostty.bash");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(&script, "").unwrap();
    let command = [bash.clone()];
    let checkout = server.checkout.as_str();
    let site = site(&server);
    let site: Vec<&str> = site.iter().map(String::as_str).collect();
    let told = ["--terminal", "--environment", "<given>", "--cwd", checkout, "--"];
    let helper = [&["container", "exec"][..], &site, &told].concat();

    let injected = started(&start(&server, &handle, &command), &server.host);
    assert_eq!(injected.argv, [&helper[..], &[bash.as_str(), "--posix"]].concat());
    let history = format!("{}/.bash_history", server.layout.home);
    let integration = [
        ("ENV", script.as_str()),
        ("GHOSTTY_BASH_INJECT", "1"),
        ("HISTFILE", history.as_str()),
        ("GHOSTTY_BASH_UNEXPORT_HISTFILE", "1"),
    ];
    let mut expected = koyos(&server, &handle, &integration);
    expected.remove("KOYO_WORKTREE");
    assert_eq!(injected.given, expected);
    let asked = testing::ran(&server.standin).pop().unwrap();
    assert_eq!(asked.program, [bash.as_str(), "--version"]);
    let read = (server.standin.requests().iter())
        .any(|request| request.query("path").as_deref() == Some(script.as_str()));
    assert!(read, "the script is looked for in the container");
    server.standin.assert_nothing_on_a_command_line(&[TOKEN]);

    fs::remove_file(&script).unwrap();
    let left = started(&start(&server, &handle, &command), &server.host);
    assert_eq!(left.argv, [&helper[..], &[bash.as_str()]].concat());
    assert!(!left.given.contains_key("ENV"), "{:?}", left.given);
}
