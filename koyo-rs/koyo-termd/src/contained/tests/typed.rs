//! What a held client types reaches the terminals it attached alone.

use std::path::Path;

use bytes::Bytes;
use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_client::TerminalServiceClient;
use koyo_term_control::client::{Attachment, SESSION_HEADER};

use super::moved::wait_for;
use super::*;

/// A terminal that writes what it's typed to `file`, called `name`, at `place`.
fn writing(name: &str, place: Place, file: &Path) -> OpenRequest {
    let writes = format!("exec /bin/cat > '{}'", file.display());
    OpenRequest {
        size: Some(Size::cells(60, 12)),
        ..OpenRequest::new(place, Naming::Exactly(name.into()), Program::argv(vec!["/bin/sh".into(), "-c".into(), writes]))
    }
}

/// The terminal `handle` shown to `client`.
fn attach(client: &Client, handle: &Handle) -> Attachment {
    client.ask(|c| c.attach(handle, Some(Size::cells(60, 12)), AttachMode::Control, None)).unwrap()
}

/// What a client held to `web` is answered when it shows `handle` and types into it in the
/// session `session`, which isn't its own, on a connection of its own through its door.
fn in_anothers_session(server: &Server, session: &str, handle: &Handle) -> tonic::Code {
    let line = format!("{{\"worktree\":{:?}}}\n", server.web.display().to_string());
    let stream = server.served.contained(&server.daemon, &line);
    let start = pb::AttachStart {
        handle: handle.0.clone(),
        size: None,
        mode: pb::AttachMode::Control.into(),
        since_offset: None,
    };
    let asked = [
        pb::attach_request::Kind::Start(start),
        pb::attach_request::Kind::Input(Bytes::from_static(b"stray\n")),
        pb::attach_request::Kind::Paste("stray\n".into()),
    ];
    let asked = asked.map(|kind| pb::AttachRequest { kind: Some(kind) });
    let mut request = tonic::Request::new(futures::stream::iter(asked));
    request.metadata_mut().insert(SESSION_HEADER, session.parse().unwrap());
    koyo_rpc::runtime().unwrap().block_on(async move {
        let (channel, _ended) = koyo_rpc::channel::on(stream).await.unwrap();
        let answer = TerminalServiceClient::new(channel).attach(request).await;
        answer.err().unwrap().code()
    })
}

/// A held client's input and paste reach its own worktree's terminal, which it attached and
/// holds, on the stream it attached it on. Naming the person's session, where the person has
/// another worktree's terminal attached, is refused before anything typed is read, so nothing
/// it types reaches that terminal.
#[test]
fn a_held_clients_input_and_paste_reach_only_what_it_attached() {
    let server = server("termd-held-typed");
    let (theirs, mine) = (server.api.join("typed"), server.web.join("typed"));
    let person = person(&server);
    let persons = person.open(&writing("theirs", of(Selector::Path(server.api.clone())), &theirs)).unwrap();
    let shown = attach(&person, &persons.handle);
    let held = held(&server, ClientKind::Relay);
    let refused = in_anothers_session(&server, &person.welcome.session, &persons.handle);
    assert_eq!(refused, tonic::Code::FailedPrecondition);
    let own = held.open(&writing("mine", of(Selector::Current), &mine)).unwrap();
    let typing = attach(&held, &own.handle);
    held.ask(|c| c.claim(&own.handle, false, None)).unwrap();
    typing.typist.input(b"typed\n").unwrap();
    typing.typist.paste("pasted\n").unwrap();
    wait_for(|| fs::read_to_string(&mine).is_ok_and(|text| text.contains("pasted")));
    assert_eq!(fs::read_to_string(&mine).unwrap(), "typed\npasted\n");
    shown.typist.input(b"own\n").unwrap();
    wait_for(|| fs::read_to_string(&theirs).is_ok_and(|text| text.contains("own")));
    assert_eq!(fs::read_to_string(&theirs).unwrap(), "own\n", "only the person's own typing");
}
