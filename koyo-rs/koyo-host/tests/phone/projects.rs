//! A host's projects through the phone (`docs/remote.md` 7.2): a host whose workspace service
//! speaks another protocol shows that service behind, while its chats work (5.5); and a phone
//! that listed a host's projects, chats and terminals is told of a project the host's Mac adds
//! there, and of the chats and terminals another phone makes, unasked (D13).

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixListener;
use std::path::Path;

use koyo_frame::{Behind, Side};
use koyo_gateway_control::Service;
use koyo_phone::{Answer, PhoneError, Request, ServiceState, Update};
use koyo_workspace_control::{PROTOCOL, ServerFrame};

use super::{HEARTBEAT, Host, PROGRAM, TestPhone, agent_host, scratch, stands, started};

/// Answers every hello at `socket` as a workspace service of the next protocol does: this side
/// is behind, and needs Koyo 99.0.
fn ahead_at(socket: &Path) {
    std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
    let listener = UnixListener::bind(socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut hello = String::new();
            let _ = BufReader::new(&stream).read_line(&mut hello);
            let behind = ServerFrame::Behind {
                protocol: PROTOCOL + 1,
                release: "99.0".to_owned(),
                behind: Behind {
                    side: Side::Client,
                    needs: "99.0".to_owned(),
                },
            };
            let mut line = serde_json::to_vec(&behind).unwrap();
            line.push(b'\n');
            let _ = (&stream).write_all(&line);
        }
    });
}

#[test]
fn a_workspace_of_another_protocol_stands_behind_while_the_chats_work() {
    let program = Path::new(PROGRAM);
    let beta = Host::new(&scratch("beta"), "beta", program, &agent_host(), HEARTBEAT).unwrap();
    ahead_at(&beta.workspace_socket());
    beta.start_gateway(0).unwrap();

    let phone = TestPhone::new();
    phone.join(&beta);
    let host = beta.device().unwrap();
    let refused = phone.phone().request(Request::Projects { host });
    assert!(
        matches!(
            &refused,
            Err(PhoneError::Service {
                service: Service::Workspace,
                ..
            })
        ),
        "a workspace of another protocol answered {refused:?}"
    );
    let threads = phone.phone().request(Request::Threads { host });
    assert!(
        matches!(threads, Ok(Answer::Threads(_))),
        "the chats didn't work beside it: {threads:?}"
    );
    let behind = ServiceState::Behind(Behind {
        side: Side::Client,
        needs: "99.0".to_owned(),
    });
    phone.until_state("the workspace behind, the chats online", |state| {
        stands(state, host, Service::Workspace) == Some(behind.clone())
            && stands(state, host, Service::Chats) == Some(ServiceState::Online)
    });
}

#[test]
fn a_phone_that_listed_a_hosts_lists_is_told_of_what_another_device_makes_there() {
    let alpha = started("alpha");
    let first = TestPhone::new();
    first.join(&alpha);
    let second = TestPhone::new();
    second.join(&alpha);
    let host = alpha.device().unwrap();
    let listed = second.phone().request(Request::Projects { host }).unwrap();
    assert_eq!(listed, Answer::Done);
    let listed = second.phone().request(Request::Threads { host }).unwrap();
    assert_eq!(listed, Answer::Threads(Vec::new()));
    let listed = second.phone().request(Request::Terminals {
        host,
        worktree: None,
    });
    assert_eq!(listed, Ok(Answer::Terminals(Vec::new())));
    second.until_state("the workspace service online", |state| {
        stands(state, host, Service::Workspace) == Some(ServiceState::Online)
    });

    let project = alpha.project("project").unwrap();
    second.until(
        "the project the host's Mac added in the second phone's list",
        |update| match update {
            Update::Projects(projects)
                if projects
                    .iter()
                    .flat_map(|listed| &listed.worktrees)
                    .any(|worktree| worktree.host == host && worktree.checkout.path == project) =>
            {
                Some(())
            }
            _ => None,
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
    second.until(
        "the new chat in the second phone's list",
        |update| match update {
            Update::Threads { threads, .. }
                if threads.iter().any(|thread| thread.id == made.id) =>
            {
                Some(())
            }
            _ => None,
        },
    );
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
    second.until(
        "the new terminal in the second phone's list",
        |update| match update {
            Update::Terminals { terminals, .. }
                if terminals
                    .iter()
                    .any(|terminal| terminal.record.handle == opened.handle) =>
            {
                Some(())
            }
            _ => None,
        },
    );
}
