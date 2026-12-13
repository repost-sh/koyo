//! Stopping another build's daemon to start this one's (`docs/terminals.md` 5.1).

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use koyo_term_control::{ClientError, ClientKind, DaemonCommand, Hello, OwnDaemon, TermDir};

/// A daemon of an old build, as a released one is, that never stops when asked: it holds the
/// lock with its pid, writes its build as released daemons do, a protocol and a version this
/// build doesn't speak, listens on the socket, hangs up on whatever it's sent, after noting
/// that something was, and ignores SIGTERM.
const DEAF_DAEMON: &str = r#"
use Fcntl qw(:flock);
use IO::Socket::UNIX;
my ($lock, $socket, $version, $heard) = @ARGV;
$SIG{TERM} = "IGNORE";
open(my $held, "+>", $lock) or die "lock: $!";
flock($held, LOCK_EX) or die "flock: $!";
syswrite($held, "$$");
open(my $build, ">", $version) or die "version: $!";
print $build "protocol 6\ndaemon 29\nrelease 0.1.10\n";
close($build);
unlink $socket;
my $server = IO::Socket::UNIX->new(Type => SOCK_STREAM(), Local => $socket, Listen => 8)
    or die "listen: $!";
print "ready\n";
STDOUT->flush();
while (my $client = $server->accept()) {
    if (sysread($client, my $byte, 1)) { open(my $note, ">", $heard); close($note); }
    close($client);
}
"#;

#[test]
fn an_old_builds_daemon_is_known_by_its_version_file_and_killed_so_this_builds_can_start() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("stop-deaf");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("scratch");
    let dir = TermDir::at(&root);
    let mut deaf = Command::new("perl")
        .arg("-e")
        .arg(DEAF_DAEMON)
        .arg(dir.lock())
        .arg(dir.socket())
        .arg(dir.version())
        .arg(root.join("heard"))
        .stdout(Stdio::piped())
        .spawn()
        .expect("perl");
    let mut ready = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(deaf.stdout.take().expect("stdout")),
        &mut ready,
    )
    .expect("ready");
    assert!(koyo_daemon::connect(&dir.socket()).is_ok(), "it listens");

    let own = OwnDaemon::new(dir.clone(), DaemonCommand::binary("/usr/bin/false"));
    let hello = Hello::new(ClientKind::App, "test", "0");
    let asked = own.connection(&hello);
    assert!(
        matches!(asked, Err(ClientError::OtherBuild(ref which)) if which.contains("daemon 29")),
        "{:?}",
        asked.err()
    );
    std::thread::park_timeout(Duration::from_millis(200));
    assert!(!root.join("heard").exists(), "the client spoke to it");

    let start = Instant::now();
    let stopped = OwnDaemon::stop(&dir, &Hello::new(ClientKind::App, "test", "0"));
    let took = start.elapsed();
    let alive = deaf.try_wait().expect("its state").is_none();
    if alive {
        let _ = deaf.kill();
    }
    let status = deaf.wait().expect("it ends");
    assert!(!alive, "still running after the stop answered {stopped:?}");

    assert!(stopped.is_ok(), "stopped: {stopped:?}");
    assert!(
        koyo_daemon::connect(&dir.socket()).is_err(),
        "nothing listens"
    );
    assert!(!status.success(), "killed, not ended by itself: {status:?}");
    assert!(took < Duration::from_secs(12), "within the waits: {took:?}");
    let _ = std::fs::remove_dir_all(&root);
}
