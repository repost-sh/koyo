use std::cell::Cell;

use super::*;

fn put(writer: &mut impl Write, text: &str) -> io::Result<()> {
    write(writer, |body| {
        body.extend_from_slice(text.as_bytes());
        Ok::<_, io::Error>(())
    })
}

fn take(reader: &mut impl Read) -> io::Result<Option<String>> {
    read(reader, |body| String::from_utf8(body.to_vec()))
}

#[test]
fn frames_round_trip_and_a_clean_end_is_none() {
    let long = "x".repeat(70_000);
    let mut stream = Vec::new();
    for text in ["a", "", &long] {
        put(&mut stream, text).unwrap();
    }
    assert_eq!(
        &stream[..5],
        [1, 0, 0, 0, b'a'],
        "a little-endian length, then the body"
    );
    let mut reader = stream.as_slice();
    assert_eq!(take(&mut reader).unwrap().as_deref(), Some("a"));
    assert_eq!(take(&mut reader).unwrap().as_deref(), Some(""));
    assert_eq!(take(&mut reader).unwrap(), Some(long));
    assert_eq!(take(&mut reader).unwrap(), None);
}

#[test]
fn a_frame_cut_short_is_an_error() {
    let mut stream = Vec::new();
    put(&mut stream, "hello").unwrap();
    stream.truncate(stream.len() - 1);
    assert!(take(&mut stream.as_slice()).is_err());
}

#[test]
fn a_frame_larger_than_the_limit_is_refused_unread() {
    let mut stream = u32::try_from(MAX_FRAME + 1).unwrap().to_le_bytes().to_vec();
    stream.extend([0; 16]);
    let error = take(&mut stream.as_slice()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn a_message_larger_than_a_frame_is_not_sent() {
    let mut stream = Vec::new();
    let error = put(&mut stream, &"x".repeat(MAX_FRAME + 1)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(stream.is_empty());
}

#[test]
fn a_body_that_isnt_the_message_is_invalid_data() {
    let mut stream = Vec::new();
    write(&mut stream, |body| {
        body.push(0xff);
        Ok::<_, io::Error>(())
    })
    .unwrap();
    let error = take(&mut stream.as_slice()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

struct Counted<'a> {
    bytes: &'a [u8],
    reads: &'a Cell<usize>,
}

impl Read for Counted<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.reads.set(self.reads.get() + 1);
        self.bytes.read(into)
    }
}

#[test]
fn frames_are_heard_in_order_through_a_buffer_until_the_stream_ends() {
    let said = ["a", "bb", "ccc"];
    let mut stream = Vec::new();
    for text in said {
        put(&mut stream, text).unwrap();
    }
    let reads = Cell::new(0);
    let counted = Counted {
        bytes: &stream,
        reads: &reads,
    };
    let heard: Vec<String> = frames(counted, take).collect();
    assert_eq!(heard, said);
    assert!(
        reads.get() <= said.len(),
        "{} frames took {} reads",
        said.len(),
        reads.get()
    );
}

#[test]
fn frames_end_at_the_first_that_fails() {
    let mut stream = Vec::new();
    for text in ["a", "b"] {
        put(&mut stream, text).unwrap();
    }
    stream[4] = 0xff;
    let heard: Vec<String> = frames(stream.as_slice(), take).collect();
    assert!(heard.is_empty(), "{heard:?}");
}

/// A hello as these tests say it: the version, then a word.
fn say(stream: &mut impl Write, version: u32, word: &str) {
    write(stream, |body| {
        body.extend_from_slice(&version.to_le_bytes());
        body.extend_from_slice(word.as_bytes());
        Ok::<_, io::Error>(())
    })
    .unwrap();
}

fn hear(frame: &mut &[u8]) -> io::Result<Option<(u32, String)>> {
    read(frame, |body| {
        let (version, word) = body.split_at_checked(4).ok_or("no version")?;
        let version = u32::from_le_bytes(version.try_into()?);
        Ok::<_, Box<dyn Error + Send + Sync>>((version, String::from_utf8(word.to_vec())?))
    })
}

#[test]
fn a_hello_in_our_version_is_heard_and_what_follows_it_is_left_for_the_reader() {
    let (mut ours, mut theirs) = UnixStream::pair().unwrap();
    say(&mut theirs, 3, "hi");
    put(&mut theirs, "after").unwrap();
    let heard = hello(&mut ours, HELLO_WITHIN, End::App, 3, hear).unwrap();
    assert_eq!(heard, "hi");
    let after = take(&mut ours).unwrap();
    assert_eq!(after.as_deref(), Some("after"));
}

#[test]
fn a_hello_in_another_version_is_a_mismatch_naming_both() {
    let (mut ours, mut theirs) = UnixStream::pair().unwrap();
    say(&mut theirs, 4, "hi");
    let refused = hello(&mut ours, HELLO_WITHIN, End::App, 3, hear).unwrap_err();
    let mismatch = refused
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Mismatch>());
    assert_eq!(mismatch, Some(&Mismatch { app: 3, host: 4 }));
    let said = refused.to_string();
    assert!(said.contains('3') && said.contains('4'), "{said}");
}

#[test]
fn a_link_that_ends_or_stays_silent_has_no_hello() {
    let (mut ours, theirs) = UnixStream::pair().unwrap();
    theirs.shutdown(std::net::Shutdown::Write).unwrap();
    let ended = hello(&mut ours, HELLO_WITHIN, End::App, 3, hear).unwrap_err();
    assert_eq!(ended.kind(), io::ErrorKind::InvalidData, "{ended}");
    let (mut ours, _theirs) = UnixStream::pair().unwrap();
    let silent = hello(&mut ours, Duration::from_millis(50), End::App, 3, hear).unwrap_err();
    assert_eq!(silent.kind(), io::ErrorKind::TimedOut, "{silent:?}");
}

#[test]
fn a_hello_from_an_end_that_has_since_closed_is_still_heard() {
    let (mut ours, mut theirs) = UnixStream::pair().unwrap();
    say(&mut theirs, 4, "hi");
    drop(theirs);
    let refused = hello(&mut ours, HELLO_WITHIN, End::App, 3, hear).unwrap_err();
    let mismatch = refused
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Mismatch>());
    assert_eq!(mismatch, Some(&Mismatch { app: 3, host: 4 }), "{refused:?}");
}

#[test]
fn a_hello_said_a_byte_at_a_time_still_has_to_come_within_its_time() {
    let (mut ours, mut theirs) = UnixStream::pair().unwrap();
    let mut said = Vec::new();
    say(&mut said, 3, &"x".repeat(100));
    let dripping = std::thread::spawn(move || {
        for byte in said {
            if theirs.write_all(&[byte]).is_err() {
                return;
            }
            std::thread::park_timeout(Duration::from_millis(20));
        }
    });
    let started = Instant::now();
    let heard = hello(&mut ours, Duration::from_millis(200), End::App, 3, hear);
    let took = started.elapsed();
    drop(ours);
    dripping.join().unwrap();
    assert!(
        matches!(&heard, Err(error) if error.kind() == io::ErrorKind::TimedOut),
        "a hello given 200 ms took {took:?}: {heard:?}"
    );
    assert!(
        took < Duration::from_secs(1),
        "a hello given 200 ms took {took:?}"
    );
}

#[test]
fn a_hello_larger_than_a_hello_can_be_is_refused_before_its_body_comes() {
    let (mut ours, mut theirs) = UnixStream::pair().unwrap();
    let declared = u32::try_from(HELLO_MAX + 1).unwrap();
    theirs.write_all(&declared.to_le_bytes()).unwrap();
    let started = Instant::now();
    let refused = hello(&mut ours, Duration::from_secs(1), End::App, 3, hear);
    assert!(
        matches!(&refused, Err(error) if error.kind() == io::ErrorKind::InvalidData),
        "after {:?}: {refused:?}",
        started.elapsed()
    );
}

#[test]
fn both_ends_of_a_mismatched_link_say_so_in_the_same_words() {
    let (mut app, mut host) = UnixStream::pair().unwrap();
    say(&mut app, 3, "app");
    say(&mut host, 4, "host");
    let at_the_app = hello(&mut app, HELLO_WITHIN, End::App, 3, hear).unwrap_err();
    let at_the_host = hello(&mut host, HELLO_WITHIN, End::Host, 4, hear).unwrap_err();
    assert_eq!(at_the_app.to_string(), at_the_host.to_string());
}

#[test]
fn a_token_is_the_same_only_byte_for_byte() {
    assert!(same_token("secret", "secret"));
    assert!(!same_token("secreT", "secret"));
    assert!(!same_token("secre", "secret"));
    assert!(!same_token("", "secret"));
}

#[test]
fn comparing_tokens_takes_as_long_wherever_they_differ() {
    let token = "a".repeat(1 << 20);
    let (early, late) = (format!("b{}", &token[1..]), format!("{}b", &token[1..]));
    let timed = |given: &str| {
        let started = Instant::now();
        std::hint::black_box(same_token(std::hint::black_box(given), &token));
        started.elapsed()
    };
    let (mut first, mut last) = (Duration::MAX, Duration::MAX);
    for _ in 0..25 {
        first = first.min(timed(&early));
        last = last.min(timed(&late));
    }
    assert!(
        last < first * 4 && first < last * 4,
        "a token wrong in its first byte is refused in {first:?}, one wrong in its last in {last:?}"
    );
}
