//! Places against a stand-in Incus that runs every exec here, exactly as it is asked for, and
//! acts on this machine's files at the paths given, so a container's layout is a folder in the
//! test's scratch (`docs/cloud.md` 9, "Places"). A piped exec that can be signalled starts
//! through `setsid`, which macOS doesn't have, and a signal reads `/proc`, so their tests run in
//! Linux alone (`script/linux`).

#![expect(clippy::unwrap_used, reason = "a test fails loudly at the step that broke")]

mod files;
mod given;
mod of;
#[cfg(target_os = "linux")]
mod piped;
mod run;
#[cfg(target_os = "linux")]
mod signals;
mod terminal;

use std::fs;
use std::io::Read as _;
use std::path::Path;

use koyo_incus::testing::Standin;
use koyo_place::{Config, Container, Exec, Layout, Output, Place, Places, Shell, Size, Terminal};

/// A stand-in, the layout its container `web` is given in the test's scratch, the checkout
/// `<work>/web`, and the container's place, started for Koyo's execs: its records folder made.
struct Web {
    standin: Standin,
    layout: Layout,
    checkout: String,
    container: Container,
}

fn web(name: &str) -> Web {
    let standin = Standin::here(name).unwrap();
    let root = standin.socket.with_file_name("layout");
    fs::create_dir(&root).unwrap();
    let root = fs::canonicalize(root).unwrap();
    let layout = Layout {
        work: folder(&root, "work"),
        home: folder(&root, "home"),
        doors: None,
    };
    let checkout = format!("{}/web", layout.work);
    fs::create_dir(&checkout).unwrap();
    let places = Places::new(standin.client(), layout.clone());
    let container = match places.of(Path::new(&checkout)) {
        Place::Container(container) => Some(container),
        Place::Here => None,
    };
    let container = container.unwrap();
    container.make_records().unwrap();
    Web {
        standin,
        layout,
        checkout,
        container,
    }
}

fn folder(root: &Path, name: &str) -> String {
    let folder = root.join(name);
    fs::create_dir(&folder).unwrap();
    folder.into_os_string().into_string().unwrap()
}

/// The first step of every exec given an environment: the file `$0` opened, removed, and read.
const GIVEN: &str = r#"exec 4<"$0" && /bin/rm -- "$0" && . /dev/fd/4 && exec 4<&- && "#;

/// [`GIVEN`], then `then`.
fn given(then: &str) -> String {
    format!("{GIVEN}{then}")
}

/// `argv` with the paths of the files in `web`'s records folder an exec was given, its
/// environment's and then its pid record's, as `<given>` and `<record>`.
fn placed(web: &Web, mut argv: Vec<String>) -> Vec<String> {
    let files = format!("{}/koyo-exec-", web.layout.records());
    let mut names = ["<given>", "<record>"].into_iter();
    for word in argv.iter_mut().filter(|word| word.starts_with(&files)) {
        names.next().unwrap().clone_into(word);
    }
    argv
}

/// The names of the files in `web`'s records folder: the pid records of what runs.
fn records(web: &Web) -> Vec<String> {
    let entries = fs::read_dir(web.layout.records()).unwrap();
    (entries.map(|entry| entry.unwrap().file_name().into_string().unwrap())).collect()
}

/// Runs `exec` in a terminal of `web`'s, in `shell`, to its end: what it wrote, and its status.
fn in_terminal(web: &Web, exec: &Exec<'_>, shell: Shell) -> (String, i32) {
    let size = Size { width: 80, height: 24 };
    let Terminal { input, output, running } =
        web.container.start_terminal(exec, shell, size).unwrap();
    let written = String::from_utf8(read_to_end(output)).unwrap();
    drop(input);
    (written, running.wait().unwrap())
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn config(pairs: &[(&str, &str)]) -> Config {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn read_to_end(mut output: Output) -> Vec<u8> {
    let mut bytes = Vec::new();
    output.read_to_end(&mut bytes).unwrap();
    bytes
}

/// Reads `output` until what it has read holds `expected`, which a terminal may follow with its
/// prompt at once; returns what it has read.
fn read_until(output: &mut Output, expected: &[u8]) -> Vec<u8> {
    let mut read = Vec::new();
    let mut chunk = [0; 4096];
    while !read.windows(expected.len()).any(|window| window == expected) {
        let count = output.read(&mut chunk).unwrap();
        assert!(count > 0, "the output ended at {:?}", String::from_utf8_lossy(&read));
        read.extend_from_slice(&chunk[..count]);
    }
    read
}
