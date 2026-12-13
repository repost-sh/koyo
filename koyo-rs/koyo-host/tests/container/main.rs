//! `koyo container exec` against a stand-in Incus that runs every exec here, exactly as it is
//! asked for, its container's folders in the test's scratch (`docs/cloud.md` 9); and a CLI chat
//! in a container, which runs through the same path. The command holds its signals from the
//! start of its process, before any thread, so each test runs this binary again as the command
//! (`inside`), told the stand-in's socket, and drives it as the agent host and the terminal
//! daemon do: its input, its output, its signals, its terminal. It is a binary of its own, which
//! owns its main thread (`harness = false`), and runs its tests one after another. A piped
//! program starts through `setsid`, which macOS doesn't have, and a signal reads `/proc`, so
//! their tests run in Linux alone (`script/linux`); a terminal's run on the Mac too.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "a test fails loudly at the step that broke, and this binary says what it ran as \
              libtest does"
)]

mod chat;
mod failed;
mod given;
mod inside;
#[cfg(target_os = "linux")]
mod piped;
#[cfg(target_os = "linux")]
mod signals;
mod terminal;

use std::fs;
use std::io::{Read, Write as _};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use koyo_incus::testing::Standin;
use koyo_place::container_exec::Given;
use koyo_place::{Config, Layout, Place, Places, testing};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

/// Set for a run of this binary as the command: the stand-in's socket.
const STANDIN: &str = "KOYO_CONTAINER_TEST_STANDIN";
/// How long anything a test waits for may take.
const WAIT: Duration = Duration::from_secs(60);
/// The first step every program the command runs starts from: the file of its environment, `$0`,
/// opened, removed and read, then its process id written to its pid record, `$1`.
const RECORD: &str = concat!(
    r#"exec 4<"$0" && /bin/rm -- "$0" && . /dev/fd/4 && exec 4<&- && "#,
    r#"echo $$ >"$1" && shift && exec "$@""#,
);

type Test = (&'static str, fn());

fn main() -> ExitCode {
    if let Some(socket) = std::env::var_os(STANDIN) {
        return inside::run(Path::new(&socket), std::env::args().skip(1).collect());
    }
    let mut tests: Vec<Test> = Vec::new();
    tests.extend_from_slice(chat::TESTS);
    tests.extend_from_slice(failed::TESTS);
    tests.extend_from_slice(given::TESTS);
    tests.extend_from_slice(terminal::TESTS);
    #[cfg(target_os = "linux")]
    {
        tests.extend_from_slice(piped::TESTS);
        tests.extend_from_slice(signals::TESTS);
    }
    harness(&tests, std::env::args().skip(1))
}

/// Runs the tests libtest's arguments `args` choose, one after another, and says how each went.
fn harness(tests: &[Test], args: impl Iterator<Item = String>) -> ExitCode {
    let mut args = args.peekable();
    let (mut list, mut exact, mut ignored) = (false, false, false);
    let (mut filters, mut skips) = (Vec::new(), Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--list" => list = true,
            "--exact" => exact = true,
            "--ignored" => ignored = true,
            "--skip" => skips.extend(args.next()),
            "--test-threads" | "--format" | "--color" | "--logfile" | "-Z" => drop(args.next()),
            flag if flag.starts_with('-') => {}
            _ => filters.push(arg),
        }
    }
    let matches = |name: &str, filter: &String| {
        if exact { name == filter } else { name.contains(filter.as_str()) }
    };
    let chosen: Vec<&Test> = (tests.iter())
        .filter(|_| !ignored)
        .filter(|(name, _)| filters.is_empty() || filters.iter().any(|f| matches(name, f)))
        .filter(|(name, _)| !skips.iter().any(|skip| name.contains(skip.as_str())))
        .collect();
    if list {
        for (name, _) in &chosen {
            println!("{name}: test");
        }
        return ExitCode::SUCCESS;
    }
    println!("\nrunning {} tests", chosen.len());
    let mut failed = Vec::new();
    for (name, test) in &chosen {
        let passed = panic::catch_unwind(AssertUnwindSafe(test)).is_ok();
        println!("test {name} ... {}", if passed { "ok" } else { "FAILED" });
        if !passed {
            failed.push(*name);
        }
    }
    let result = if failed.is_empty() { "ok" } else { "FAILED" };
    let passed = chosen.len() - failed.len();
    println!(
        "\ntest result: {result}. {passed} passed; {} failed; {} filtered out\n",
        failed.len(),
        tests.len() - chosen.len()
    );
    if failed.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// A stand-in, the layout its containers are given in the test's scratch, and the checkout
/// `<work>/web` of its container `web`.
struct Web {
    standin: Standin,
    layout: Layout,
    checkout: String,
}

fn web(name: &str) -> Web {
    let standin = Standin::here(name).unwrap();
    let root = standin.socket.with_file_name("layout");
    for folder in ["work", "home"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    let layout = layout(&standin.socket);
    let checkout = format!("{}/web", layout.work);
    fs::create_dir(&checkout).unwrap();
    let places = Places::new(standin.client(), layout.clone());
    if let Place::Container(container) = places.of(Path::new(&checkout)) {
        container.make_records().unwrap();
    }
    Web {
        standin,
        layout,
        checkout,
    }
}

/// The layout of the stand-in at `socket`, the folders beside it.
fn layout(socket: &Path) -> Layout {
    let root = fs::canonicalize(socket.with_file_name("layout")).unwrap();
    let folder = |name: &str| root.join(name).into_os_string().into_string().unwrap();
    Layout {
        work: folder("work"),
        home: folder("home"),
        doors: None,
    }
}

/// `environment` in a file of the test's own, for the command to be named and take, as its
/// callers write it.
fn environment_file(web: &Web, environment: &[(&str, &str)]) -> Given {
    let folder = web.standin.socket.with_file_name("given");
    fs::create_dir_all(&folder).unwrap();
    let environment: Config = (environment.iter())
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    Given::write(&folder, &environment).unwrap()
}

/// This binary, run as the command given `words`, on `web`'s stand-in, with the environment
/// `environment` and the stand-in's socket alone; its standard streams piped.
fn piped(web: &Web, words: &[&str], environment: &[(&str, &str)]) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(words)
        .env_clear()
        .env(STANDIN, &web.standin.socket)
        .envs(environment.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// This binary run as the command given `words`, on `web`'s stand-in, in a terminal of `rows`
/// and `cols` of its own, with the environment `environment` and the stand-in's socket alone.
struct InTerminal {
    child: Box<dyn portable_pty::Child + Send + Sync>,
    master: Box<dyn MasterPty + Send>,
    keys: Box<dyn std::io::Write + Send>,
    screen: Heard,
}

fn in_terminal(web: &Web, words: &[&str], environment: &[(&str, &str)], size: (u16, u16)) -> InTerminal {
    let pair = native_pty_system().openpty(pty_size(size)).unwrap();
    let mut command = CommandBuilder::new(std::env::current_exe().unwrap());
    command.args(words);
    command.env_clear();
    command.env(STANDIN, &web.standin.socket);
    for (name, value) in environment {
        command.env(name, value);
    }
    let child = pair.slave.spawn_command(command).unwrap();
    drop(pair.slave);
    let screen = Heard::from(pair.master.try_clone_reader().unwrap());
    let keys = pair.master.take_writer().unwrap();
    InTerminal {
        child,
        master: pair.master,
        keys,
        screen,
    }
}

impl InTerminal {
    #[cfg(target_os = "linux")]
    fn pid(&self) -> u32 {
        self.child.process_id().unwrap()
    }

    fn type_keys(&mut self, keys: &str) {
        self.keys.write_all(keys.as_bytes()).unwrap();
    }

    fn resize(&self, size: (u16, u16)) {
        self.master.resize(pty_size(size)).unwrap();
    }

    /// What its screen showed to the end, and the status it ended with.
    fn ended(mut self) -> (String, u32) {
        let shown = String::from_utf8(self.screen.rest()).unwrap();
        let mut child = self.child;
        let status = within("the command's end", move || child.wait().unwrap());
        (shown, status.exit_code())
    }
}

fn pty_size((rows, cols): (u16, u16)) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// What a stream says, read on a thread of its own, so a test waits for it with a deadline.
struct Heard {
    chunks: Receiver<Vec<u8>>,
    read: Vec<u8>,
}

impl Heard {
    fn from(mut stream: impl Read + Send + 'static) -> Heard {
        let (sent, chunks) = mpsc::channel();
        std::thread::spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(count @ 1..) = stream.read(&mut chunk) {
                if sent.send(chunk[..count].to_vec()).is_err() {
                    return;
                }
            }
        });
        Heard {
            chunks,
            read: Vec::new(),
        }
    }

    /// Reads until what it has read holds `expected`, and returns what it read up to its end.
    fn until(&mut self, expected: &str) -> String {
        let deadline = Instant::now() + WAIT;
        loop {
            let found = (self.read.windows(expected.len()))
                .position(|window| window == expected.as_bytes());
            if let Some(at) = found {
                let read: Vec<u8> = self.read.drain(..at + expected.len()).collect();
                return String::from_utf8(read).unwrap();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.chunks.recv_timeout(left) {
                Ok(chunk) => self.read.extend(chunk),
                Err(error) => panic!(
                    "never {expected:?} ({error}): {:?}",
                    String::from_utf8_lossy(&self.read)
                ),
            }
        }
    }

    /// The rest, to its end.
    fn rest(&mut self) -> Vec<u8> {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.chunks.recv_timeout(left) {
                Ok(chunk) => self.read.extend(chunk),
                Err(RecvTimeoutError::Disconnected) => return std::mem::take(&mut self.read),
                Err(RecvTimeoutError::Timeout) => panic!(
                    "it never ended: {:?}",
                    String::from_utf8_lossy(&self.read)
                ),
            }
        }
    }
}

/// The command run piped: what it wrote on each output, to its end, once `input` is written and
/// its input closed, and its status.
fn ran(mut child: Child, input: &str) -> (String, String, ExitStatus) {
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    let mut stdout = Heard::from(child.stdout.take().unwrap());
    let mut stderr = Heard::from(child.stderr.take().unwrap());
    let (out, err) = (stdout.rest(), stderr.rest());
    let status = within("the command's end", move || child.wait().unwrap());
    (String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap(), status)
}

/// Runs `work` on a thread of its own, and what it returns, unless it takes longer than
/// [`WAIT`]: then the test fails, saying `what` never came.
fn within<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sent, received) = mpsc::channel();
    std::thread::spawn(move || drop(sent.send(work())));
    received
        .recv_timeout(WAIT)
        .unwrap_or_else(|error| panic!("{what} never came: {error}"))
}

/// The argv of the exec the stand-in ran `index`th, the path of the file of its environment
/// given as `<given>` and its pid record's as `<record>`.
fn argv(web: &Web, index: usize) -> Vec<String> {
    let record = format!("{}/koyo-exec-", web.layout.records());
    let ran = testing::ran(&web.standin).swap_remove(index);
    let mut argv = ran.exec.argv;
    for word in &mut argv {
        if ran.given.as_ref() == Some(word) {
            "<given>".clone_into(word);
        } else if word.starts_with(&record) {
            "<record>".clone_into(word);
        }
    }
    argv
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// Sends the command whose process is `pid` the signal `signal`, as the terminal daemon or the
/// agent host does.
#[cfg(target_os = "linux")]
fn signal(pid: u32, signal: libc::c_int) {
    let pid = i32::try_from(pid).unwrap();
    // SAFETY: `kill` reads its two numbers alone; the process is this test's child, not reaped.
    assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
}
