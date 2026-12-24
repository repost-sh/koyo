//! A pipe asked for a sign of life each beat: gone once it was silent for a few, and not before,
//! whatever the other end is slow at, nor for the beats the process slept through.

use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::UnixStream;
use tokio::time::{sleep, timeout};

use super::silence::BEATS;
use super::*;

const BEAT: Duration = Duration::from_millis(100);

/// A pipe asked each beat, how its connection stands, and its other end.
fn pipe() -> (Watched, watch::Receiver<Stands>, UnixStream) {
    let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
    theirs.set_nonblocking(true).unwrap();
    let (standing, stands) = watch::channel(Stands::Up);
    let (_, hanging_up) = watch::channel(false);
    let io = Pipe::from(ours).on_runtime().unwrap();
    let telling = (standing, watch::Sender::new(()));
    let watched = Watched::new(io, telling, Some(Silence::new(BEAT)), hanging_up);
    (watched, stands, UnixStream::from_std(theirs).unwrap())
}

fn on_runtime(test: impl Future<Output = ()>) {
    (tokio::runtime::Builder::new_current_thread().enable_all())
        .build()
        .unwrap()
        .block_on(test);
}

#[test]
fn a_silent_pipe_is_gone_after_a_few_beats() {
    on_runtime(async {
        let (mut ours, stands, _theirs) = pipe();
        let since = Instant::now();
        let gone = ours.read_u8().await.unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::TimedOut);
        assert_eq!(*stands.borrow(), Stands::Silent);
        assert!(since.elapsed() >= BEAT * BEATS, "{:?}", since.elapsed());
    });
}

#[test]
fn a_pipe_something_comes_on_now_and_then_stays() {
    on_runtime(async {
        let (mut ours, stands, mut theirs) = pipe();
        for _ in 0..4 {
            let (heard, ()) = tokio::join!(ours.read_u8(), async {
                sleep(BEAT * (BEATS - 2)).await;
                theirs.write_u8(7).await.unwrap();
            });
            assert_eq!(heard.unwrap(), 7);
        }
        assert_eq!(*stands.borrow(), Stands::Up);
    });
}

/// A large file going up a slow network: its other end says nothing until it has it all.
#[test]
fn a_pipe_whose_other_end_takes_what_is_sent_slowly_stays() {
    on_runtime(async {
        let (ours, stands, mut theirs) = pipe();
        let (mut reads, mut writes) = tokio::io::split(ours);
        let sending = async {
            loop {
                writes.write_all(&[0; 256]).await.unwrap();
            }
        };
        let taking = async {
            let mut some = vec![0; 16 * 1024];
            loop {
                sleep(BEAT).await;
                let _ = theirs.read(&mut some).await.unwrap();
            }
        };
        let all = async { tokio::join!(sending, taking, reads.read_u8()) };
        assert!(timeout(BEAT * BEATS * 3, all).await.is_err());
        assert_eq!(*stands.borrow(), Stands::Up);
    });
}

/// iOS suspends the app with its connections: back, it hasn't asked for a sign of life yet.
#[test]
fn the_beats_the_process_slept_through_are_one() {
    on_runtime(async {
        let (mut ours, stands, mut theirs) = pipe();
        assert!(timeout(BEAT / 2, ours.read_u8()).await.is_err());
        std::thread::park_timeout(BEAT * BEATS * 3);
        let (heard, ()) = tokio::join!(ours.read_u8(), async {
            sleep(BEAT * 2).await;
            theirs.write_u8(7).await.unwrap();
        });
        assert_eq!(heard.unwrap(), 7);
        assert_eq!(*stands.borrow(), Stands::Up);
    });
}
