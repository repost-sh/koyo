//! Incus's REST API on top of HTTP: where a request goes, and what its answer says, sync, async
//! (an operation, waited for) or a refusal.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::IncusError;
use crate::http::{self, Body, Request, Response};
use crate::Client;

/// What a name or a path may hold as it is in an address; everything else is percent-encoded.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// A request's path and query, under `/1.0`.
pub(crate) struct Target(String);

impl Target {
    /// `/1.0` and `segments`, each encoded.
    pub fn new(segments: &[&str]) -> Target {
        Target::under("/1.0", segments)
    }

    /// `/internal` and `segments`, each encoded: what Incus answers beside its REST API, as
    /// whether it's ready, which `incus admin waitready` asks.
    pub fn internal(segments: &[&str]) -> Target {
        Target::under("/internal", segments)
    }

    fn under(root: &str, segments: &[&str]) -> Target {
        let mut path = String::from(root);
        for segment in segments {
            path.push('/');
            path.extend(utf8_percent_encode(segment, UNRESERVED));
        }
        Target(path)
    }

    #[must_use]
    pub fn query(mut self, key: &str, value: &str) -> Target {
        self.0.push(if self.0.contains('?') { '&' } else { '?' });
        self.0.push_str(key);
        self.0.push('=');
        self.0.extend(utf8_percent_encode(value, UNRESERVED));
        self
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What an object was when it was read, which a change to it names so Incus refuses the change
/// if someone changed the object since (`If-Match`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Etag(pub(crate) String);

/// An answer Incus gave.
pub(crate) struct Answer {
    /// What it answered: an object, a list, or the operation it started.
    pub metadata: Value,
    pub etag: Option<Etag>,
    /// The operation it started, for an async answer.
    pub operation: Option<String>,
}

/// An operation, as Incus renders it.
#[derive(Deserialize)]
pub(crate) struct Operation {
    pub status: String,
    #[serde(default)]
    pub status_code: u16,
    #[serde(default)]
    pub err: String,
    #[serde(default)]
    pub metadata: Value,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    error_code: u16,
    #[serde(default)]
    error: String,
    #[serde(default)]
    metadata: Value,
}

impl Client {
    /// `segments` in the client's project.
    pub(crate) fn scoped(&self, segments: &[&str]) -> Target {
        Target::new(segments).query("project", &self.project)
    }

    /// Sends a request and reads Incus's answer to it; a refusal is an error.
    pub(crate) fn request(
        &self,
        what: &str,
        method: &'static str,
        target: &Target,
        headers: Vec<(&'static str, String)>,
        body: Body<'_>,
    ) -> Result<Answer, IncusError> {
        let response = self.send(what, method, target, headers, body)?;
        answer(what, &response)
    }

    /// What Incus answers a `GET` of `target` as it is, for an answer that isn't its JSON: a
    /// file's contents. A refusal is an error.
    pub(crate) fn fetch(&self, what: &str, target: &Target) -> Result<Response, IncusError> {
        let response = self.send(what, "GET", target, Vec::new(), Body::Empty)?;
        if response.status == 200 {
            return Ok(response);
        }
        Err(refusal(what, &response))
    }

    fn send(
        &self,
        what: &str,
        method: &'static str,
        target: &Target,
        headers: Vec<(&'static str, String)>,
        body: Body<'_>,
    ) -> Result<Response, IncusError> {
        let request = Request {
            method,
            target: target.as_str(),
            headers,
            body,
        };
        http::send(&self.socket, request).map_err(|error| IncusError::connection(what, &error))
    }

    /// What Incus answers a `GET` of `target`, read as a `T`.
    pub(crate) fn read<T: DeserializeOwned>(
        &self,
        what: &str,
        target: &Target,
    ) -> Result<T, IncusError> {
        let answer = self.request(what, "GET", target, Vec::new(), Body::Empty)?;
        decode(what, answer.metadata)
    }

    /// Asks Incus for a change, done once it answers or, when it started an operation for it,
    /// once the operation succeeded.
    pub(crate) fn change(
        &self,
        what: &str,
        method: &'static str,
        target: &Target,
        headers: Vec<(&'static str, String)>,
        body: Body<'_>,
    ) -> Result<(), IncusError> {
        let answer = self.request(what, method, target, headers, body)?;
        if let Some(operation) = answer.operation {
            self.succeeded(what, &operation)?;
        }
        Ok(())
    }

    /// Waits for `operation` to end, however it ends.
    pub(crate) fn wait_operation(
        &self,
        what: &str,
        operation: &str,
    ) -> Result<Operation, IncusError> {
        let target = self
            .scoped(&["operations", operation, "wait"])
            .query("timeout", "-1");
        self.read(what, &target)
    }

    /// Waits for `operation` to end, and says why it failed when it did.
    fn succeeded(&self, what: &str, operation: &str) -> Result<Operation, IncusError> {
        let operation = self.wait_operation(what, operation)?;
        if operation.status == "Success" {
            Ok(operation)
        } else {
            Err(IncusError::incus(what, operation.status_code, operation.err))
        }
    }
}

/// The error Incus answered `response`, a refusal of the request `what`.
pub(crate) fn refusal(what: &str, response: &Response) -> IncusError {
    match answer(what, response) {
        Err(refusal) => refusal,
        Ok(_) => IncusError::answer(what, format!("HTTP {} without its error", response.status)),
    }
}

/// Reads Incus's envelope. Its type says what it is, whatever the HTTP status: an operation
/// waited for answers 200 before it knows how the operation ends.
fn answer(what: &str, response: &Response) -> Result<Answer, IncusError> {
    let envelope: Envelope = serde_json::from_slice(&response.body).map_err(|error| {
        IncusError::answer(what, format!("HTTP {} that isn't its JSON: {error}", response.status))
    })?;
    match envelope.kind.as_str() {
        "sync" => Ok(Answer {
            metadata: envelope.metadata,
            etag: response.header("ETag").map(|etag| Etag(etag.to_owned())),
            operation: None,
        }),
        "async" => {
            let Some(id) = envelope.metadata.get("id").and_then(Value::as_str) else {
                return Err(IncusError::answer(what, "an operation without an id"));
            };
            Ok(Answer {
                operation: Some(id.to_owned()),
                metadata: envelope.metadata,
                etag: None,
            })
        }
        "error" => Err(IncusError::incus(what, envelope.error_code, envelope.error)),
        other => Err(IncusError::answer(what, format!("an answer of type {other:?}"))),
    }
}

/// `metadata` read as a `T`.
pub(crate) fn decode<T: DeserializeOwned>(what: &str, metadata: Value) -> Result<T, IncusError> {
    serde_json::from_value(metadata)
        .map_err(|error| {
            IncusError::answer(what, format!("an object not as its API says: {error}"))
        })
}

/// `value` as a JSON body.
pub(crate) fn json(value: &Value) -> Body<'static> {
    Body::Json(value.to_string().into_bytes())
}
