//! The service on the server, started as its daemon starts it and served in this process as the
//! daemon serves it, and a client of it over a connection of its own.

use super::*;

/// The service of `dir`, on the server laid out as `layout`, once its preparation has ended, and
/// Cloud said ready.
pub(super) fn start_service(
    root: &Path,
    dir: &WorkspaceDir,
    standin: &Standin,
    layout: &Layout,
) -> (Arc<Service>, koyo_rpc::serve::Server<Origin>) {
    let host = Host {
        name: SERVER.to_owned(),
        home: root.join("host-home"),
        shell: PathBuf::from("/bin/sh"),
        data_dir: root.join("data"),
        waits_for_login: false,
    };
    let reach = Reach {
        terminals: Terminals::new(root.join("t.sock"), "1.0.0".into()),
        agents: Agents::new(root.join("a.sock"), "1.0.0".into()),
        gateway: GatewayDir::at(root.join("gateway")),
        incus: standin.socket.clone(),
        meminfo: root.join("meminfo"),
        layout: layout.clone(),
        own: Own {
            program: root.join("install").join("current").join("koyo"),
            words: Vec::new(),
        },
        editor: Install {
            tree: None,
            idle: crate::editor::IDLE_STOP,
            listens: crate::editor::LISTENS_WITHIN,
        },
    };
    let service = Service::new("1.0.0".into(), host, Store::load(dir).unwrap(), reach).unwrap();
    let served = serving(&service);
    let client = connect(&served);
    let (states, _following) = client.follow_cloud().unwrap();
    let deadline = Instant::now() + WAIT;
    let mut cloud = states.recv_deadline(deadline).unwrap();
    while matches!(cloud.readiness, Readiness::Preparing { .. }) {
        cloud = states.recv_deadline(deadline).unwrap();
    }
    let ready = Cloud {
        readiness: Readiness::Ready,
        ..cloud
    };
    service.say_cloud(&ready, false);
    (service, served)
}

/// The server of `service`, in this process, as the daemon serves it: what each connection to
/// it is handed to.
fn serving(service: &Arc<Service>) -> koyo_rpc::serve::Server<Origin> {
    crate::rpc::server(service).unwrap()
}

/// A client of the service `served` serves, over a connection of its own.
pub(super) fn connect(served: &koyo_rpc::serve::Server<Origin>) -> Workspace {
    let client = served.accepted().connect(Origin::Here).unwrap();
    Workspace::on(client, "1.0.0").unwrap()
}
use crate::editor::Install;
