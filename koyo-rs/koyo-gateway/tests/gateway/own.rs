//! The machine's own gateway as its clients reach it (`koyo_gateway_control::own`): a gateway of
//! another build is stopped, and this build's started in its place.

use std::ffi::OsString;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use koyo_gateway_control::framing;
use koyo_gateway_control::{
    DAEMON_VERSION, Failure, GatewayDir, Listening, LocalHello, OwnGateway, Request, Welcome,
};

use super::Host;

#[test]
fn a_gateway_of_another_build_is_stopped_and_this_builds_started_in_its_place() {
    let mut host = Host::new("own");
    host.network = "none";
    let stopped = other_build(&host.dir);
    let told = host.told(Command::new(env!("CARGO_BIN_EXE_koyo-gateway")), 0);
    let program = told.get_program().to_owned();
    let args: Vec<OsString> = told.get_args().map(ToOwned::to_owned).collect();
    let envs: Vec<(OsString, OsString)> = (told.get_envs())
        .filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())))
        .collect();
    let own = OwnGateway::new(host.dir.clone(), move || {
        let mut command = Command::new(&program);
        command.args(&args).envs(envs.clone());
        command
    });

    let mut client = own.connect().unwrap();
    assert_eq!(client.welcome().version, DAEMON_VERSION);
    assert!(stopped.try_recv().is_ok(), "the other build's gateway wasn't asked to stop");
    assert_eq!(client.status().unwrap().listening, Listening::Off);
}

/// A gateway of another build on `dir`'s socket, which says another version on each connection
/// as it comes and takes `Stop` alone, as one does; then goes. What it says once it's asked to
/// stop, before it goes.
fn other_build(dir: &GatewayDir) -> Receiver<()> {
    std::fs::create_dir_all(dir.root()).unwrap();
    let socket = dir.socket();
    let listener = koyo_daemon::bind(&socket).unwrap();
    let (asked, stopped) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let (asked, socket) = (asked.clone(), socket.clone());
            std::thread::spawn(move || {
                if framing::read::<LocalHello>(&stream).is_err() {
                    return;
                }
                let welcome = Welcome {
                    version: DAEMON_VERSION + 1,
                    release: "0.0.1".to_owned(),
                };
                framing::write(&stream, &welcome).unwrap();
                if let Ok(Request::Stop) = framing::read::<Request>(&stream) {
                    framing::write(&stream, &Ok::<(), Failure>(())).unwrap();
                    asked.send(()).ok();
                    std::fs::remove_file(&socket).unwrap();
                }
            });
        }
    });
    stopped
}
