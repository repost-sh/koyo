use std::path::Path;
use std::time::Duration;

use koyo_rpc::Caller;
use koyo_term_control::{
    ClientKind, Hello, OpenRequest, Place, Program, TermDir, Welcome,
};
use tokio::sync::oneshot;

use super::*;
use crate::contained::TermReach;
use crate::host::{Built, Host};
use crate::registry::Registry;
use crate::request::RequestBody;
use crate::server::Daemon;

const WAIT: Duration = Duration::from_secs(10);

/// A session of the person's app with `daemon`, made in this process as a `Watch` makes one.
fn person(daemon: &Daemon) -> Arc<Client> {
    let hello = Hello::new(ClientKind::App, "test", "0");
    let id = daemon.next_client_id();
    let (client, events) = Client::new(id, (Caller::Here, TermReach::Daemon), hello, |actor| {
        Welcome {
            session: format!("{id:x}"),
            actor: actor.clone(),
            release: "0".into(),
            daemon_version: 0,
        }
    });
    drop(events);
    daemon.add_client(Arc::clone(&client));
    client
}

/// The reply to a call of `client`'s, and where its answer comes.
fn asking<T>(client: &Arc<Client>) -> (Reply<T>, oneshot::Receiver<Result<T, ProtocolError>>) {
    let (answer, answered) = oneshot::channel();
    (Reply::new(Arc::clone(client), answer), answered)
}

/// The answer that comes on `answered`, within [`WAIT`].
fn answer<T>(answered: oneshot::Receiver<Result<T, ProtocolError>>) -> Result<T, ProtocolError> {
    let runtime = koyo_rpc::runtime().unwrap();
    let within = async { tokio::time::timeout(WAIT, answered).await };
    runtime.block_on(within).unwrap().unwrap()
}

/// A daemon at `name` under the target folder, from nothing, whose login shell gives a `PATH`.
fn daemon(name: &str) -> Arc<Daemon> {
    let root = Path::new(env!("KOYO_TARGET_DIR")).join("test-daemons").join(name);
    let _ = std::fs::remove_dir_all(&root);
    let dir = TermDir::at(&root);
    let (stopper, _stopping) = koyo_daemon::stopper().unwrap();
    let login = "printf 'PATH=/usr/bin:/bin\\0'";
    let shell = crate::host::tests::stub_shell("respawn-login", login);
    let folders = ("/data".into(), "/data/term".into());
    let host = Host::new("0", "/koyo".into(), folders, shell, koyo_place::Site::server().places());
    let registry = Registry::load(dir.registry(), &host);
    Arc::new(Daemon::new(dir, registry, stopper, host))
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
    let person = person(&daemon);
    let program = Program::argv(["/bin/sh", "-c", "[ ! -e again ] || sleep 30"].map(Into::into).to_vec());
    let place = Place::NoWorktree { cwd: cwd.clone() };
    let open = OpenRequest::new(place, program);
    let (reply, answered) = asking(&person);
    daemon.request(&person, RequestBody::Open { open, reply }).unwrap();
    let terminal = answer(answered).unwrap().handle;
    let deadline = Instant::now() + WAIT;
    while daemon.record(&terminal).unwrap().exit.is_none() {
        assert!(Instant::now() < deadline, "the program didn't exit within {WAIT:?}");
        std::thread::park_timeout(Duration::from_millis(20));
    }
    std::fs::write(cwd.join("again"), "").unwrap();
    let session = daemon.session(&terminal).unwrap();
    let live = session.live.record.lock().clone().unwrap();
    let asked = [asking(&person), asking(&person)].map(|(reply, answered)| {
        let launch = crate::session::launch(&daemon, &live, None).unwrap();
        let built = Built {
            command: live.command.clone(),
            chat: live.chat.clone(),
            process: live.process.clone(),
            runs: live.runs.clone(),
            typed: None,
        };
        let close_after_exit = CloseAfterExit::Never;
        session.tx.send(Cmd::Respawn { launch, built, close_after_exit, reply }).unwrap();
        answered
    });
    let answered = asked.map(|answered| answer(answered).unwrap().incarnation);
    daemon.stop();
    daemon.finish(Programs::End);
    assert_eq!(answered, [2, 2]);
}
