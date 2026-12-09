//! koyo-incus against a stand-in Incus on a socket (`docs/cloud.md` 9): each operation's
//! request, exec's streams and control, a project's lifecycle events, and errors.

#![expect(clippy::unwrap_used, reason = "a test fails loudly at the step that broke")]

mod api;
mod events;
mod exec;
mod files;
mod model;

use koyo_incus::Config;
use koyo_incus::testing::Standin;
use serde_json::Value;

pub fn config(pairs: &[(&str, &str)]) -> Config {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

/// The stand-in's requests but the operations' waits: method, target and JSON body.
pub fn changes(standin: &Standin) -> Vec<(String, String, Value)> {
    standin
        .changes()
        .into_iter()
        .map(|request| {
            let body = if request.body.is_empty() {
                Value::Null
            } else {
                request.json()
            };
            (request.method, request.target, body)
        })
        .collect()
}

pub fn change(method: &str, target: &str, body: Value) -> (String, String, Value) {
    (method.to_owned(), target.to_owned(), body)
}
