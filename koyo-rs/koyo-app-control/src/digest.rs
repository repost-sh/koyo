//! The catalog's digest: what two builds compare to know they serve the same operations, so
//! nobody writes a number to raise. It covers what a call does (each operation's name, scopes,
//! hints, reach, and input and output schemas) and leaves out what only describes it: the
//! descriptions, titles and examples, at every depth of a schema, since doc comments become
//! descriptions.

use std::fmt::Write as _;

use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};

use crate::{Descriptor, catalog};

/// This build's catalog's digest, as lowercase hex.
pub fn catalog_digest() -> String {
    digest_of(&catalog())
}

/// The digest of `catalog`, as lowercase hex.
pub fn digest_of(catalog: &[Descriptor]) -> String {
    let mut hash = Sha256::new();
    for descriptor in catalog {
        let info = &descriptor.info;
        let scopes: Vec<&str> = (std::iter::once(&info.scope).chain(info.also))
            .map(|scope| scope.id())
            .collect();
        let entry = json!([
            info.name,
            scopes,
            [info.hints.read_only, info.hints.destructive, info.hints.idempotent],
            info.reach.id(),
            schema(&Value::Object(descriptor.input_schema.clone())),
            schema(&Value::Object(descriptor.output_schema.clone())),
        ]);
        hash.update(entry.to_string().as_bytes());
        hash.update(b"\n");
    }
    let mut hex = String::with_capacity(64);
    for byte in hash.finalize() {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// A schema without what describes it, its keys in order. The values of `enum`, `const` and
/// `default` are data, kept as they are; the keys of a map of named schemas are names, so a
/// property called `title` stays.
fn schema(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut kept = Map::new();
            for (key, value) in sorted(map) {
                let value = match key.as_str() {
                    "description" | "title" | "examples" => continue,
                    "enum" | "const" | "default" => value.clone(),
                    "properties" | "patternProperties" | "$defs" | "definitions"
                    | "dependentSchemas" => named(value),
                    _ => schema(value),
                };
                kept.insert(key.clone(), value);
            }
            Value::Object(kept)
        }
        Value::Array(items) => Value::Array(items.iter().map(schema).collect()),
        other => other.clone(),
    }
}

/// A map of names to schemas, each schema without what describes it.
fn named(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            sorted(map)
                .map(|(name, value)| (name.clone(), schema(value)))
                .collect(),
        ),
        other => schema(other),
    }
}

fn sorted(map: &Map<String, Value>) -> impl Iterator<Item = (&String, &Value)> {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_unstable_by_key(|(key, _)| *key);
    entries.into_iter()
}
