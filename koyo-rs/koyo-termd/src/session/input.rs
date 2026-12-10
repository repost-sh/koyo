//! What a terminal's program is given: its input, written in the order it was sent by a thread
//! of the terminal's own, which waits for room while the program doesn't read, so the session's
//! thread never does; and the signals sent to it, each once the input sent before it reached the
//! terminal, or at once while that input waits on the program to read.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsRawFd as _;
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender, unbounded};
use koyo_term_control::Handle;
use parking_lot::{Condvar, Mutex};

use super::pty::wait_for;

/// The program's input, as the session gives it.
pub struct Input {
    queue: Sender<Vec<u8>>,
    given: Arc<Given>,
}

/// How far the writer is with what it was given, told as it changes.
#[derive(Default)]
struct Given {
    progress: Mutex<Progress>,
    changed: Condvar,
}

#[derive(Default)]
struct Progress {
    /// Bytes given and not yet written.
    pending: usize,
    /// Whether the writer waits on the program to make room.
    waiting: bool,
    /// Whether a write failed, which ended the writer.
    ended: bool,
}

impl Given {
    fn update(&self, change: impl FnOnce(&mut Progress)) {
        change(&mut self.progress.lock());
        self.changed.notify_all();
    }
}

impl Input {
    /// Starts the writer of `of`'s program on a thread named `thread`: it writes to `writer`,
    /// waiting on `room`, a copy of the terminal's descriptor, while the program doesn't read.
    /// It ends once the session let go of the terminal and all was written, or at a write that
    /// failed, as one does once the program's side closed.
    pub fn start(
        writer: Box<dyn Write + Send>,
        room: File,
        of: Handle,
        thread: String,
    ) -> io::Result<Input> {
        let (queue, taken) = unbounded::<Vec<u8>>();
        let given = Arc::new(Given::default());
        let writing = Arc::clone(&given);
        std::thread::Builder::new()
            .name(thread)
            .spawn(move || write(writer, &room, &taken, &writing, &of))?;
        Ok(Input { queue, given })
    }

    /// Gives the program `bytes`, after what it was given before; refused once a write failed,
    /// which ended the writer.
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let ended = || io::Error::new(io::ErrorKind::BrokenPipe, "the program's input ended");
        let mut progress = self.given.progress.lock();
        if progress.ended {
            return Err(ended());
        }
        progress.pending += bytes.len();
        self.queue.send(bytes.to_vec()).map_err(|_gone| {
            progress.pending -= bytes.len();
            ended()
        })
    }

    /// Waits for what the program was given to reach its terminal, so what's done to it next
    /// comes after: not while that waits on the program to read, nor once the writer ended. It
    /// never waits on the program, only on the writer, which writes without waiting while
    /// there's room.
    pub fn caught_up(&self) {
        let mut progress = self.given.progress.lock();
        self.given.changed.wait_while(&mut progress, |progress| {
            progress.pending > 0 && !progress.waiting && !progress.ended
        });
    }
}

/// The writer: what `taken` brings, written to `writer` in order, said in `given` as it goes.
fn write(
    mut writer: Box<dyn Write + Send>,
    room: &File,
    taken: &Receiver<Vec<u8>>,
    given: &Given,
    of: &Handle,
) {
    while let Ok(bytes) = taken.recv() {
        let written = write_all(writer.as_mut(), room, &bytes, given);
        given.update(|progress| {
            progress.pending -= bytes.len();
            progress.ended = written.is_err();
        });
        if let Err(error) = written {
            log::warn!("{of}: the program's input ended: {error}");
            return;
        }
    }
}

/// Writes all of `bytes` to the program, waiting on `room` while it doesn't read, as `given`
/// says.
fn write_all(writer: &mut dyn Write, room: &File, mut bytes: &[u8], given: &Given) -> io::Result<()> {
    while !bytes.is_empty() {
        match writer.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                given.update(|progress| progress.waiting = true);
                let waited = wait_for(room.as_raw_fd(), libc::POLLOUT);
                given.update(|progress| progress.waiting = false);
                waited?;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    writer.flush()
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::os::unix::net::UnixStream;
    use std::time::{Duration, Instant};

    use super::*;

    /// An input on `ours`, the program's side being `theirs`, which reads nothing until asked.
    fn input() -> (Input, UnixStream) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let room = File::from(std::os::fd::OwnedFd::from(ours.try_clone().unwrap()));
        let input = Input::start(Box::new(ours), room, Handle("term_test".into()), "test".into());
        (input.unwrap(), theirs)
    }

    /// Whether `caught_up` returns within the test's patience, on a thread of its own.
    fn catches_up(input: &Arc<Input>) -> bool {
        let (done, returned) = crossbeam_channel::bounded(1);
        let waiting = Arc::clone(input);
        std::thread::spawn(move || {
            waiting.caught_up();
            let _ = done.send(());
        });
        returned.recv_timeout(Duration::from_secs(10)).is_ok()
    }

    /// What's done to the program after input waits for that input to reach its terminal: each
    /// time, all that was given is there to read by then.
    #[test]
    fn what_comes_after_input_waits_for_it_to_reach_the_terminal() {
        let (input, mut theirs) = input();
        theirs.set_nonblocking(true).unwrap();
        let mut buf = [0u8; 64];
        for _ in 0..200 {
            input.write(b"abc").unwrap();
            input.caught_up();
            assert_eq!(theirs.read(&mut buf).unwrap(), 3);
        }
    }

    /// Input the program doesn't read holds up nothing done to it after: here more than its
    /// side holds, which it never reads.
    #[test]
    fn input_the_program_doesn_t_read_holds_up_nothing_after_it() {
        let (input, _theirs) = input();
        input.write(&vec![b'x'; 8 << 20]).unwrap();
        assert!(catches_up(&Arc::new(input)), "caught_up waited on the program");
    }

    /// Once the program's side closed, the write under way fails, which ends the writer: nothing
    /// waits on what was given after it, never to be written, and what's given from then on is
    /// refused. Here the writer waits for room as the program's side closes, more given after.
    #[test]
    fn once_the_program_s_side_closed_its_input_ends() {
        let (input, theirs) = input();
        let input = Arc::new(input);
        input.write(&vec![b'x'; 8 << 20]).unwrap();
        assert!(catches_up(&input), "caught_up waited on the program");
        input.write(b"never written").unwrap();
        drop(theirs);
        let until = Instant::now() + Duration::from_secs(10);
        while input.write(b"").is_ok() && Instant::now() < until {
            std::thread::park_timeout(Duration::from_millis(1));
        }
        assert!(input.write(b"after").is_err(), "the input never ended");
        assert!(catches_up(&input), "caught_up waited on an ended writer");
    }
}
