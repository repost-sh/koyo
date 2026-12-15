//! The app's control folder in a data folder deeper than a socket's address holds, as a long user
//! name or `KOYO_DATA_DIR` makes it: the app, working in its data folder, claims it and listens on
//! both its sockets; and from the gateway's own folder, where the gateway works, its socket is
//! reached as a client reaches it, and its forwarded socket as the gateway does, by the path the
//! gateway is told.

use std::io::{Read as _, Write as _};

use koyo_app_api::rpc::{self, control_folder};
use koyo_daemon::SOCKET_PATH_MAX;
use koyo_gateway_control::GatewayDir;

#[test]
fn the_apps_sockets_too_deep_for_their_address_are_bound_and_reached_through_the_gateway() {
    let checkout = std::fs::canonicalize(env!("KOYO_CHECKOUT")).unwrap();
    let name = format!("app-{}-{}", std::process::id(), "d".repeat(60));
    let data = checkout.join(".superpowers/t").join(name);
    let folder = control_folder(&data);
    assert!(
        folder.socket().as_os_str().len() > SOCKET_PATH_MAX,
        "{} is short",
        folder.socket().display()
    );

    koyo_daemon::work_in(&data).unwrap();
    let claimed = rpc::claim(&folder, "0.0.0").unwrap();
    let forwarded = claimed.listen_forwarded(&folder).unwrap();
    assert!(
        std::fs::metadata(folder.socket()).is_ok() && std::fs::metadata(folder.forwarded()).is_ok(),
        "the sockets are in their folder"
    );

    let gateway = GatewayDir::in_data(&data);
    koyo_daemon::work_in(gateway.root()).unwrap();
    let mut client = rpc::reach(&folder).unwrap();
    let (mut served, _) = claimed.listener.accept().unwrap();
    let mut passed = koyo_daemon::connect(&folder.forwarded()).unwrap();
    let (mut taken, _) = forwarded.accept().unwrap();
    client.write_all(b"ping").unwrap();
    passed.write_all(b"pass").unwrap();
    let (mut heard, mut handed) = ([0; 4], [0; 4]);
    served.read_exact(&mut heard).unwrap();
    taken.read_exact(&mut handed).unwrap();
    assert_eq!((&heard, &handed), (b"ping", b"pass"));
    std::fs::remove_dir_all(&data).unwrap();
}
