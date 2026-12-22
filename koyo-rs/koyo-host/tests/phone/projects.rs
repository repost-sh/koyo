//! A host's projects through the phone: a host whose workspace service lacks the calls the phone
//! makes shows that service behind, while its chats work; and a phone that follows the home on a
//! host is told of a project the host's Mac adds there, and of the chats and terminals another
//! phone makes in it, unasked (D13).

use std::path::Path;

use koyo_host::daemons::Machine;
use koyo_phone::{Answer, PhoneError, Request, Service, ServiceState, State};
use koyo_rpc::Origin;
use tonic::service::Routes;

use super::{Host, PROGRAM, TestPhone, agent_host, homes, scratch, stands, started};

/// Serves at `socket`, a daemon's forwarded socket, as every daemon's server does, and none of
/// the workspace service: a service of a build before the phone's, which lacks every call it
/// makes.
fn behind_at(socket: &Path) {
    std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
    let listener = koyo_daemon::bind(socket).unwrap();
    let (accepted, incoming) = koyo_rpc::serve::accepted();
    let serving = koyo_rpc::serve::serve(incoming, |_| Routes::default(), std::future::pending());
    koyo_rpc::runtime().unwrap().spawn(serving);
    std::thread::spawn(move || accepted.hand_every(&listener, &Origin::Forwarded));
}

#[test]
fn a_workspace_that_lacks_the_phones_calls_stands_behind_while_the_chats_work() {
    let program = Path::new(PROGRAM);
    let agents = agent_host();
    let programs = (program, agents.as_path());
    let beta = Host::new(&scratch("beta"), "beta", programs, Machine::Mac).unwrap();
    behind_at(&beta.workspace().forwarded());
    beta.start_gateway(0).unwrap();

    let phone = TestPhone::new();
    phone.join(&beta);
    let host = beta.device().unwrap();
    let refused = phone.phone().request(Request::Home { host });
    assert!(
        matches!(
            &refused,
            Err(PhoneError::Service {
                service: Service::Workspace,
                ..
            })
        ),
        "a workspace that lacks the call answered {refused:?}"
    );
    phone.until_state("the workspace behind, as of the host's build", |state| {
        let State::Member { devices, .. } = state else {
            return false;
        };
        let built = devices.iter().find(|device| device.key == host);
        let behind = built.map(|device| ServiceState::Behind {
            build: device.build.clone(),
        });
        stands(state, host, Service::Workspace) == behind
            && stands(state, host, Service::Chats) == Some(ServiceState::Online)
    });
}

#[test]
fn a_phone_following_the_home_is_told_of_what_another_device_makes_there() {
    let alpha = started("alpha");
    let first = TestPhone::new();
    first.join(&alpha);
    let second = TestPhone::new();
    second.join(&alpha);
    let host = alpha.device().unwrap();
    let listed = second.phone().request(Request::Home { host });
    assert_eq!(listed, Ok(Answer::Done));
    second.until_state("the workspace service online", |state| {
        stands(state, host, Service::Workspace) == Some(ServiceState::Online)
    });

    let project = alpha.project("project").unwrap();
    second.until(
        "the project the host's Mac added in the second phone's home",
        |update| {
            let worktree = homes::at(homes::of(update)?, &project)?;
            (worktree.worktree.host == host).then_some(())
        },
    );
    let cwd = project.display().to_string();
    let Answer::Thread(made) = first
        .phone()
        .request(Request::CreateThread { host, cwd })
        .unwrap()
    else {
        panic!("a new thread was answered otherwise");
    };
    second.until("the new chat in the second phone's home", |update| {
        let sessions = homes::sessions(homes::of(update)?);
        (sessions.iter())
            .find(|(session, _)| homes::is_chat(session, &made.id.0))
            .map(drop)
    });
    let Answer::Terminal(opened) = first
        .phone()
        .request(Request::OpenTerminal {
            host,
            worktree: project,
        })
        .unwrap()
    else {
        panic!("a new terminal was answered otherwise");
    };
    second.until("the new terminal in the second phone's home", |update| {
        let sessions = homes::sessions(homes::of(update)?);
        (sessions.iter())
            .find(|(session, _)| homes::is_terminal(session, &opened.handle.0))
            .map(drop)
    });
}
