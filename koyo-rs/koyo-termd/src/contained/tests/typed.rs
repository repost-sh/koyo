//! What a held client types reaches the terminals it attached alone.

use std::path::Path;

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

/// The index `client` attached the terminal `handle` at.
fn attach(client: &Client, handle: &Handle) -> u32 {
    let attach = RequestBody::Attach { handle: handle.clone(), size: Some(Size::cells(60, 12)), mode: AttachMode::Control, since_offset: None };
    match client.ask(attach).unwrap() {
        ResponseBody::Attached { index, .. } => index,
        other => panic!("{other:?}"),
    }
}

/// Input and paste frames name an index into the client's own attachments: a held client's
/// reach its own worktree's terminal it attached and holds, and none at an index it hasn't,
/// though the person has another worktree's terminal attached at that index on their connection.
#[test]
fn a_held_clients_input_and_paste_reach_only_what_it_attached() {
    let server = server("termd-held-typed");
    let (theirs, mine) = (server.api.join("typed"), server.web.join("typed"));
    let person = person(&server);
    let persons = person.open(writing("theirs", of(Selector::Path(server.api.clone())), &theirs)).unwrap();
    let at = attach(&person, &persons.handle);
    let held = held(&server, ClientKind::Relay);
    for index in [at, at + 1, at + 2] {
        held.connection.input(index, b"stray\n").unwrap();
        held.connection.paste(index, "stray\n").unwrap();
    }
    let own = held.open(writing("mine", of(Selector::Current), &mine)).unwrap();
    let index = attach(&held, &own.handle);
    held.ask(RequestBody::Claim { handle: own.handle, takeover: false, reason: None }).unwrap();
    held.connection.input(index + 1, b"stray\n").unwrap();
    held.connection.paste(index + 1, "stray\n").unwrap();
    held.connection.input(index, b"typed\n").unwrap();
    held.connection.paste(index, "pasted\n").unwrap();
    wait_for(|| fs::read_to_string(&mine).is_ok_and(|text| text.contains("pasted")));
    assert_eq!(fs::read_to_string(&mine).unwrap(), "typed\npasted\n");
    person.connection.input(at, b"own\n").unwrap();
    wait_for(|| fs::read_to_string(&theirs).is_ok_and(|text| text.contains("own")));
    assert_eq!(fs::read_to_string(&theirs).unwrap(), "own\n", "only the person's own typing");
}
