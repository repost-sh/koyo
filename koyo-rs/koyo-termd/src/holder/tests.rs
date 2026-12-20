//! A holder in this process, its managers the test's own connections: what it relays, what it
//! keeps while none is attached, and its program's end.

use std::ffi::OsString;
use std::io::Read as _;
use std::os::unix::net::UnixStream;
use std::time::Instant;

use koyo_term_control::{Handle, Size};

use super::spec::{Spec, Start};
use super::*;

/// A holder running `script` in `sh`, served on the connections the test makes, the test's
/// process let have as many files open as a daemon is (`koyo_daemon::claim`).
fn holding(script: &str) -> Arc<Held> {
    koyo_daemon::open_as_many_as_allowed().unwrap();
    let start = Start {
        handle: Handle("term_holder_test".into()),
        spec: Spec {
            program: Some(vec!["/bin/sh".into(), "-c".into(), OsString::from(script)]),
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            cwd: "/".into(),
        },
        size: Size { rows: 24, cols: 80, cell_width_px: 8, cell_height_px: 16 },
        given: None,
    };
    let (held, child, eof) = Held::open(&start).unwrap();
    let waiting = Arc::clone(&held);
    std::thread::spawn(move || waiting.wait(child, &eof));
    held
}

/// A manager's connection to `held`: what it sends on, and what it reads from, after the hello.
fn connect(held: &Arc<Held>) -> (UnixStream, UnixStream, Hello) {
    let (manager, holder) = UnixStream::pair().unwrap();
    let serving = Arc::clone(held);
    std::thread::spawn(move || serving.serve(holder));
    let mut from = manager.try_clone().unwrap();
    let Some(ToManager::Hello(hello)) = ToManager::read(&mut from).unwrap() else {
        panic!("no hello first");
    };
    (manager, from, hello)
}

/// What comes on `from` until `text` was said, or the program's end: the output, from the
/// offsets it came at, and the end.
fn until(from: &mut UnixStream, text: &str) -> (String, Option<Ended>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut said = String::new();
    while Instant::now() < deadline {
        match ToManager::read(from).unwrap() {
            Some(ToManager::Output { bytes, .. }) => said.push_str(&String::from_utf8_lossy(&bytes)),
            Some(ToManager::Exited(ended)) => return (said, Some(ended)),
            Some(ToManager::Hello(_)) | None => break,
        }
        if said.contains(text) {
            return (said, None);
        }
    }
    (said, None)
}

#[test]
fn a_manager_sees_the_output_gives_input_and_hears_the_end_after_the_last_output() {
    let held = holding("read line; echo got:$line; exit 7");
    let (mut to, mut from, hello) = connect(&held);
    assert_eq!((hello.version, hello.pid), (VERSION, held.pid));
    ToHolder::Attach { from: 0 }.write(&mut to).unwrap();
    ToHolder::Input(b"hi\r".to_vec()).write(&mut to).unwrap();
    let (said, _) = until(&mut from, "got:hi");
    assert!(said.contains("got:hi"), "{said:?}");
    let (_, ended) = until(&mut from, "never said");
    assert_eq!(ended, Some(Ended { code: Some(7), signal: None }));
    ToHolder::Release.write(&mut to).unwrap();
    assert!(held.released.1.recv_timeout(Duration::from_secs(5)).is_ok());
}

#[test]
fn output_while_no_manager_is_attached_is_kept_for_the_next_from_its_offset() {
    let held = holding("echo one; read x; echo two; read y");
    let (mut first, mut first_from, _) = connect(&held);
    ToHolder::Attach { from: 0 }.write(&mut first).unwrap();
    let (said, _) = until(&mut first_from, "one");
    assert!(said.contains("one"));
    let seen = held.ring.lock().end();
    drop((first, first_from));

    let (mut second, mut second_from, hello) = connect(&held);
    assert_eq!(hello.ends, seen, "nothing came while no manager was there to give it input");
    ToHolder::Input(b"\r".to_vec()).write(&mut second).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while held.ring.lock().end() == seen && Instant::now() < deadline {
        std::thread::park_timeout(Duration::from_millis(20));
    }
    ToHolder::Attach { from: seen }.write(&mut second).unwrap();
    let Some(ToManager::Output { offset, bytes }) = ToManager::read(&mut second_from).unwrap() else {
        panic!("no output from the offset");
    };
    assert_eq!(offset, seen);
    assert!(String::from_utf8_lossy(&bytes).contains("two"), "{bytes:?}");
    assert!(!String::from_utf8_lossy(&bytes).contains("one"));
    ToHolder::Signal(libc::SIGKILL).write(&mut second).unwrap();
    let (_, ended) = until(&mut second_from, "never said");
    assert_eq!(ended, Some(Ended { code: None, signal: Some(libc::SIGKILL) }));
}

#[test]
fn a_manager_that_attaches_takes_the_place_of_the_one_before() {
    let held = holding("while read line; do echo said:$line; done");
    let (mut first, mut first_from, _) = connect(&held);
    ToHolder::Attach { from: 0 }.write(&mut first).unwrap();
    ToHolder::Input(b"a\r".to_vec()).write(&mut first).unwrap();
    let (said, _) = until(&mut first_from, "said:a");
    assert!(said.contains("said:a"), "the first manager is attached: {said:?}");
    let (mut second, mut second_from, _) = connect(&held);
    let seen = held.ring.lock().end();
    ToHolder::Attach { from: seen }.write(&mut second).unwrap();
    ToHolder::Input(b"x\r".to_vec()).write(&mut second).unwrap();
    let (said, _) = until(&mut second_from, "said:x");
    assert!(said.contains("said:x"), "{said:?}");
    let mut rest = Vec::new();
    let _ = first_from.read_to_end(&mut rest);
    assert!(!String::from_utf8_lossy(&rest).contains("said:x"), "the first manager was let go");
    ToHolder::Signal(libc::SIGKILL).write(&mut second).unwrap();
}

/// A manager slower than the program has more queued for it than a frame holds, and is sent it
/// in frames it reads.
#[test]
fn a_flood_reaches_a_slow_manager_whole_and_in_order() {
    let held = holding("head -c 50000000 /dev/zero | tr '\\0' 'a'; echo; echo flood-done");
    let (mut to, mut from, _) = connect(&held);
    ToHolder::Attach { from: 0 }.write(&mut to).unwrap();
    let started = Instant::now();
    let mut next = 0;
    let mut tail = String::new();
    loop {
        match ToManager::read(&mut from).unwrap() {
            Some(ToManager::Output { offset, bytes }) => {
                if next < 8_000_000 {
                    std::thread::park_timeout(Duration::from_millis(2));
                }
                assert_eq!(offset, next, "the output's offsets run on");
                next += bytes.len() as u64;
                tail = String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(64)..]).into_owned();
            }
            Some(ToManager::Exited(_)) => break,
            other => panic!("{other:?} in a flood"),
        }
        assert!(started.elapsed() < Duration::from_secs(60), "stalled at {next}");
    }
    assert!(next >= 50_000_000, "{next} bytes");
    assert!(tail.contains("flood-done"), "{tail:?}");
}
