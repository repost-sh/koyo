//! Control end to end: agents write under leases they claim,
//! another agent takes over only by asking to, a person's typing is refused while an agent
//! holds the terminal, their "Take control" takes it from any agent, and only their "Give
//! back" opens it to agents again. Pastes go on the terminal's stream, in order with the typing
//! around them, and the daemon says a refusal of one on that stream as of typing.

use std::time::Instant;

use koyo_term_control::client::{Attachment, Frame};
use koyo_term_control::{
    Actor, ActorKind, ClientKind, ControlChange, Controller, ErrorCode, ErrorDetails, EventKind,
    Handle, ProtocolError,
};

use super::{Client, ECHOER, Shows as _, StopOnDrop, WAIT, connect, test_dir, wait_until};

/// The daemon's next refusal of what was typed on `shown`'s stream.
fn refusal(shown: &Attachment) -> ProtocolError {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match shown.frames.recv_timeout(left) {
            Ok(Frame::Refused(error)) => return error,
            Ok(_) => {}
            Err(timeout) => panic!("no refusal within {WAIT:?} ({timeout})"),
        }
    }
}

/// Pastes `text` into the terminal `shown`, and the daemon's refusal of it.
fn paste_refused(shown: &Attachment, text: &str) -> ProtocolError {
    shown.typist.paste(text).unwrap();
    refusal(shown)
}

impl Client {
    fn holder(&self, handle: &Handle) -> Option<Controller> {
        (self.list().into_iter())
            .find(|summary| summary.record.handle == *handle)
            .unwrap()
            .record
            .control
            .holder
    }
}

fn holder_kind(error: &ProtocolError) -> ActorKind {
    match error.details.as_deref() {
        Some(ErrorDetails::Holder { holder }) => holder.actor().kind,
        other => panic!("{error:?} names no holder: {other:?}"),
    }
}

#[test]
fn agents_hold_by_lease_and_a_person_takes_control_until_giving_back() {
    let dir = test_dir("control");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let person = connect(&dir, ClientKind::App);
    let codex = connect(&dir, ClientKind::Relay);
    let claude = connect(&dir, ClientKind::Relay);
    let (terminal, _) = person.open("shared", &cwd, &ECHOER, false);
    let handle = terminal.handle;
    let shown = person.attach_ready(&handle);
    let at_codex = codex.attach(&handle, None);
    let at_claude = claude.attach(&handle, None);

    let early = paste_refused(&at_codex, "early\n");
    assert_eq!(early.code, ErrorCode::ControlRequired);
    codex.claim(&handle, false).unwrap();
    at_codex.typist.paste("from codex\n").unwrap();
    shown.output_until("got:from codex");

    let plain = claude.claim(&handle, false).unwrap_err();
    assert_eq!(plain.code, ErrorCode::ControlRequired);
    assert_eq!(holder_kind(&plain), ActorKind::Agent);
    claude.claim(&handle, true).unwrap();
    let taken = codex.event_until(&handle, |kind| {
        matches!(
            kind,
            EventKind::Control {
                change: ControlChange::Taken { .. },
                ..
            }
        )
    });
    let EventKind::Control {
        change: ControlChange::Taken { reason, .. },
        ..
    } = taken
    else {
        panic!("{taken:?}")
    };
    assert_eq!(reason.as_deref(), Some("rerunning tests"));
    let lost = paste_refused(&at_codex, "still me\n");
    assert_eq!(lost.code, ErrorCode::ControlTakenBy);
    shown.typist.input(b"\x1b[I").unwrap();
    shown.output_until("^[[I");
    at_claude.typist.paste("\u{15}from claude\n").unwrap();
    shown.output_until("got:from claude");
    assert!(matches!(
        person.holder(&handle),
        Some(Controller::Agent { .. })
    ));

    shown.typist.input(b"mine\r").unwrap();
    let typed = refusal(&shown);
    for error in [typed, paste_refused(&shown, "mine\n")] {
        assert_eq!(error.code, ErrorCode::ControlRequired);
        assert_eq!(holder_kind(&error), ActorKind::Agent);
    }
    assert!(matches!(
        person.holder(&handle),
        Some(Controller::Agent { .. })
    ));

    let control = person.claim(&handle, false).unwrap();
    assert!(matches!(control.holder, Some(Controller::Human { .. })));
    claude.event_until(&handle, |kind| {
        matches!(
            kind,
            EventKind::Control {
                change: ControlChange::HumanTook { .. },
                ..
            }
        )
    });
    shown.typist.input(b"mine\r").unwrap();
    shown.output_until("got:mine");
    for error in [
        paste_refused(&at_claude, "mine again\n"),
        claude.claim(&handle, true).unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::PersonHasControl);
        assert_eq!(holder_kind(&error), ActorKind::Human);
    }

    let given = person.connection.release(&handle);
    assert!(matches!(given, Ok(control) if control.holder.is_none()));
    codex.claim(&handle, false).unwrap();
    at_codex.typist.paste("back\n").unwrap();
    shown.output_until("got:back");

    codex.connection.close();
    person.event_until(&handle, |kind| {
        matches!(
            kind,
            EventKind::Control {
                change: ControlChange::Expired { .. },
                ..
            }
        )
    });
    wait_until("the lease to go", || person.holder(&handle).is_none());
}

/// Typing in a terminal no agent holds takes nothing, so an agent may still claim it; a
/// person's "Take control" holds it whoever held it.
#[test]
fn typing_in_a_free_terminal_takes_nothing_but_take_control_does() {
    let dir = test_dir("control-free");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let person = connect(&dir, ClientKind::App);
    let agent = connect(&dir, ClientKind::Relay);
    let (terminal, _) = person.open("free", &cwd, &ECHOER, false);
    let handle = terminal.handle;
    let shown = person.attach_ready(&handle);
    shown.typist.input(b"hello\r").unwrap();
    shown.output_until("got:hello");
    assert_eq!(person.holder(&handle), None);

    agent.claim(&handle, false).unwrap();
    let control = person.claim(&handle, false).unwrap();
    assert!(matches!(control.holder, Some(Controller::Human { .. })));
    assert_eq!(
        agent.claim(&handle, true).unwrap_err().code,
        ErrorCode::PersonHasControl
    );
}

/// A terminal Koyo's own service opens is Koyo's, not the person's or an agent's.
#[test]
fn a_terminal_koyo_opens_is_koyo_s() {
    let dir = test_dir("control-koyo");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let koyo = connect(&dir, ClientKind::Koyo);
    let (terminal, _) = koyo.open("web", &cwd, &ECHOER, false);
    assert_eq!(terminal.created_by, Actor::system());
}
