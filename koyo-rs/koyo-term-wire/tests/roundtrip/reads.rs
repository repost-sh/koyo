//! The opens by every naming, program and place, the reads a client asks of the host, and their
//! answers.

use koyo_term_wire::{
    Diagnostics, LogFrom, LogKind, LogRead, Naming, OpenRequest, Outcome, PROTOCOL, Place,
    Program, RequestBody, ResponseBody, Selector,
};

use crate::samples::{chat, handle};

/// The opens by every naming, program and place, and the reads.
pub(crate) fn opens_and_reads() -> Vec<RequestBody> {
    let opens = [
        (
            Place::worktree(Selector::Current),
            Naming::After("pnpm-dev".into()),
            Program::Line("pnpm dev".into()),
        ),
        (
            Place::NoWorktree {
                cwd: "/Users/ana".into(),
            },
            Naming::Shell,
            Program::Shell,
        ),
        (
            Place::worktree(Selector::Main),
            Naming::Exactly("chat".into()),
            Program::Chat(chat()),
        ),
    ]
    .map(|(place, name, program)| RequestBody::Open(OpenRequest::new(place, name, program)));
    let mut requests = opens.to_vec();
    requests.extend([
        RequestBody::ReadLog {
            handle: handle(),
            kind: LogKind::Commands,
            from: LogFrom::Tail(4 << 20),
            max_bytes: 1 << 20,
        },
        RequestBody::ReadLog {
            handle: handle(),
            kind: LogKind::Screenshots,
            from: LogFrom::Offset(1 << 33),
            max_bytes: 0,
        },
        RequestBody::ReadScreenshot {
            handle: handle(),
            path: "screenshots/2026-10-30T14-22-05.006.png".into(),
        },
        RequestBody::Diagnostics { log_bytes: 65_536 },
    ]);
    requests
}

/// The answers to the reads.
pub(crate) fn read_answers() -> Vec<Outcome> {
    vec![
        Outcome::Ok(ResponseBody::Log(LogRead {
            lines: vec!["{\"id\":1}".into()],
            next: 1 << 33,
            rotated: true,
            end: false,
        })),
        Outcome::Ok(ResponseBody::Screenshot {
            bytes: b"\x89PNG\r\n".to_vec(),
        }),
        Outcome::Ok(ResponseBody::Diagnostics(Box::new(Diagnostics {
            release: "1.9.0".into(),
            protocol: PROTOCOL,
            daemon_version: "9".into(),
            pid: 4242,
            started_ms: 1_793_377_725_006,
            clients: 2,
            terminals: 5,
            environment_error: Some("/bin/zsh -l -c 'env -0': it took more than 5s".into()),
            log: vec!["started".into()],
        }))),
    ]
}
