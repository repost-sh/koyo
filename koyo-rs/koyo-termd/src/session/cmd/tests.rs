use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use koyo_term_control::{
    ClientKind, Decoder, Event, Hello, Message, Naming, OpenRequest, Outcome, Place, Program,
    Request, RequestBody, Response, TermDir,
};

use super::*;
use crate::host::Host;
use crate::registry::Registry;
use crate::server::Daemon;

/// A connection to a daemon in this process, spoken by hand: every frame the daemon sends it is
/// read, answers to requests it never sent among them.
struct Raw {
    stream: UnixStream,
    decoder: Decoder,
}

impl Raw {
    /// Connects to `daemon`, whose side is served on a thread of its own, and says hello.
    fn connect(daemon: &Arc<Daemon>) -> Raw {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (serving, id) = (Arc::clone(daemon), daemon.next_client_id());
        std::thread::spawn(move || {
            crate::connection::serve(&serving, theirs, id, crate::contained::TermReach::Daemon);
        });
        ours.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut raw = Raw {
            stream: ours,
            decoder: Decoder::new(),
        };
        raw.send(&Message::Hello(Hello::new(ClientKind::App, "test", "0")));
        assert!(matches!(raw.next(), Message::Welcome(_)));
        raw
    }

    fn send(&mut self, message: &Message) {
        let mut out = Vec::new();
        message.encode(&mut out).unwrap();
        self.stream.write_all(&out).unwrap();
    }

    fn next(&mut self) -> Message {
        let mut buf = [0u8; 4096];
        loop {
            if let Some(frame) = self.decoder.next_frame().unwrap() {
                return Message::decode(frame).unwrap();
            }
            let n = self.stream.read(&mut buf).unwrap();
            assert!(n > 0, "the daemon closed the connection");
            self.decoder.feed(&buf[..n]);
        }
    }

    /// The answer to `req`, past what comes before it.
    fn answer(&mut self, req: u32) -> Outcome {
        loop {
            if let Message::Response(response) = self.next()
                && response.req == req
            {
                return response.outcome;
            }
        }
    }
}

/// A daemon at `name` under the target folder, from nothing, whose login shell gives a `PATH`.
fn daemon(name: &str) -> Arc<Daemon> {
    let root = Path::new(env!("KOYO_TARGET_DIR")).join("test-daemons").join(name);
    let _ = std::fs::remove_dir_all(&root);
    let dir = TermDir::at(&root);
    let registry = Registry::load(dir.registry());
    let (stopper, _stopping) = koyo_daemon::stopper().unwrap();
    let login = "printf 'PATH=/usr/bin:/bin\\0'";
    let shell = crate::host::tests::stub_shell("respawn-login", login);
    let folders = ("/data".into(), "/data/term".into());
    let host = Host::new("0", "/koyo".into(), folders, shell, koyo_place::Site::server().places());
    Arc::new(Daemon::new(dir, registry, stopper, host).unwrap())
}

/// A program two clients ask to start again at once, each before the other's ask reached its
/// session, starts once, and both are answered with the terminal as it is then: here the two
/// asks sent to the session one after the other, after its program exited, which runs for a
/// while the second time.
#[test]
fn a_program_asked_to_start_again_twice_at_once_starts_once_and_both_are_answered() {
    let daemon = daemon("respawn-twice");
    let cwd = Path::new(env!("KOYO_TARGET_DIR")).join("test-daemons").join("respawn-twice-cwd");
    let _ = std::fs::remove_dir_all(&cwd);
    std::fs::create_dir_all(&cwd).unwrap();
    let mut person = Raw::connect(&daemon);
    let program = Program::argv(["/bin/sh", "-c", "[ ! -e again ] || sleep 30"].map(Into::into).to_vec());
    let place = Place::NoWorktree { cwd: cwd.clone() };
    let open = OpenRequest::new(place, Naming::Exactly("twice".into()), program);
    person.send(&Message::Request(Request {
        req: 1,
        body: RequestBody::Open(open),
    }));
    let (mut terminal, mut exited) = (None, false);
    while terminal.is_none() || !exited {
        match person.next() {
            Message::Response(Response {
                req: 1,
                outcome: Outcome::Ok(ResponseBody::Opened { terminal: opened, .. }),
            }) => terminal = Some(opened.handle),
            Message::Event(Event {
                kind: EventKind::Exited { .. },
                ..
            }) => exited = true,
            Message::Response(other) => panic!("{other:?}"),
            _ => {}
        }
    }
    std::fs::write(cwd.join("again"), "").unwrap();
    let session = daemon.session(&terminal.unwrap()).unwrap();
    let client = daemon.clients().pop().unwrap();
    let live = session.live.record.lock().clone().unwrap();
    for req in [2, 3] {
        let launch = crate::session::launch(&daemon, &live, None).unwrap();
        let reply = Reply::new(Arc::clone(&client), req);
        let runs = (live.command.clone(), live.chat.clone());
        session.tx.send(Cmd::Respawn { launch, runs, reply }).unwrap();
    }
    let answered = [2, 3].map(|req| match person.answer(req) {
        Outcome::Ok(ResponseBody::Opened { terminal, existed }) => (existed, terminal.incarnation),
        other => panic!("{req}: {other:?}"),
    });
    daemon.stop();
    daemon.finish();
    assert_eq!(answered, [(true, 2), (true, 2)]);
}
