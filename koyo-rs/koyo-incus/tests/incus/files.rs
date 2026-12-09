//! Files pushed, pulled and deleted: their owners, mode and folders in headers, their contents
//! whole or streamed, and their paths encoded.

use koyo_incus::{Cause, Contents, Push};
use serde_json::json;

use koyo_incus::testing::{Reply, Standin};

#[test]
fn a_push_makes_its_folders_then_writes_the_file_with_its_owner_and_mode() {
    let standin = Standin::start("push", |_| Reply::Sync(json!({}))).unwrap();
    let push = Push {
        path: "/home/koyo/my project/.env",
        uid: 1000,
        gid: 1000,
        mode: 0o600,
        create_dirs: true,
    };
    standin
        .client()
        .push_file("web", &push, Contents::Bytes(b"TOKEN=1\n"))
        .unwrap();
    let requests = standin.changes();
    let targets: Vec<&str> = requests.iter().map(|request| request.target.as_str()).collect();
    let files = "/1.0/instances/web/files?project=koyo&path=";
    assert_eq!(
        targets,
        [
            format!("{files}%2Fhome"),
            format!("{files}%2Fhome%2Fkoyo"),
            format!("{files}%2Fhome%2Fkoyo%2Fmy%20project"),
            format!("{files}%2Fhome%2Fkoyo%2Fmy%20project%2F.env"),
        ]
    );
    for folder in &requests[..3] {
        assert_eq!(folder.method, "POST");
        assert_eq!(folder.header("X-Incus-type"), Some("directory"));
        assert_eq!(folder.header("X-Incus-uid"), Some("1000"));
        assert_eq!(folder.header("X-Incus-gid"), Some("1000"));
        assert_eq!(folder.header("X-Incus-mode"), None);
        assert!(folder.body.is_empty());
    }
    let file = &requests[3];
    assert_eq!(file.header("X-Incus-type"), Some("file"));
    assert_eq!(file.header("X-Incus-mode"), Some("0600"));
    assert_eq!(file.header("X-Incus-write"), Some("overwrite"));
    assert_eq!(file.header("Content-Length"), Some("8"));
    assert_eq!(file.body, b"TOKEN=1\n");
}

#[test]
fn a_push_from_a_reader_streams_it_in_chunks() {
    let standin = Standin::start("push-reader", |_| Reply::Sync(json!({}))).unwrap();
    let contents: Vec<u8> = (0..200_000_u32).map(|at| (at % 251) as u8).collect();
    let push = Push {
        path: "/home/koyo/.claude.json",
        uid: 1000,
        gid: 1000,
        mode: 0o644,
        create_dirs: false,
    };
    standin
        .client()
        .push_file("web", &push, Contents::Reader(&mut contents.as_slice()))
        .unwrap();
    let requests = standin.changes();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].header("Transfer-Encoding"), Some("chunked"));
    assert_eq!(requests[0].header("X-Incus-mode"), Some("0644"));
    assert_eq!(requests[0].body, contents);
}

#[test]
fn a_pull_reads_a_file_and_refuses_a_folder() {
    let standin = Standin::start("pull", |request| {
        if request.target.ends_with("%2Fhome%2Fkoyo") {
            Reply::File(b"[\"/1.0/instances/web/files?path=/home/koyo/.env\"]", "directory")
        } else {
            Reply::File(b"\x00binary\xff", "file")
        }
    }).unwrap();
    let client = standin.client();
    assert_eq!(client.pull_file("web", "/home/koyo/.env").unwrap(), b"\x00binary\xff");
    let error = client.pull_file("web", "/home/koyo").unwrap_err();
    assert_eq!(error.cause, Cause::Answer("a directory, not a file".to_owned()));
    assert_eq!(
        standin.changes()[0].target,
        "/1.0/instances/web/files?project=koyo&path=%2Fhome%2Fkoyo%2F.env"
    );
}

#[test]
fn a_pull_of_nothing_says_incus_s_message() {
    let standin = Standin::start("pull-missing", |_| Reply::Error(404, "Not found".to_owned())).unwrap();
    let error = standin.client().pull_file("web", "/nothing").unwrap_err();
    assert!(error.is_not_found());
    assert_eq!(error.to_string(), "pull /nothing from instance web: Not found");
}

#[test]
fn a_file_is_deleted() {
    let standin = Standin::start("delete-file", |_| Reply::Sync(json!({}))).unwrap();
    standin.client().delete_file("web", "/home/koyo/.env").unwrap();
    let request = &standin.changes()[0];
    assert_eq!(request.method, "DELETE");
    assert_eq!(request.target, "/1.0/instances/web/files?project=koyo&path=%2Fhome%2Fkoyo%2F.env");
}
