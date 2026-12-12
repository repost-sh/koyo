//! What a call reaches, from its operation and what its input names, and the catalog's
//! digest, which moves with what a call does and not with what describes it.

use koyo_app_control::{Command, Reach, catalog, digest_of};
use serde_json::{Map, Value, json};

#[cfg(test)]
fn call(operation: &str, input: Value) -> Command {
    Command::parse(operation, input).unwrap()
}

#[test]
fn a_call_reaches_what_its_kind_or_field_names() {
    let desktop = call("tab_open", json!({ "kind": "desktop" }));
    assert_eq!(desktop.reach(), Reach::Mac);
    let terminal = call("tab_open", json!({ "kind": "terminal" }));
    assert_eq!(terminal.reach(), Reach::Window);
    let page = call("pane_split", json!({ "pane": 1, "edge": "right", "kind": "browser" }));
    assert_eq!(page.reach(), Reach::Browser);
    let moved = call("pane_split", json!({ "pane": 1, "edge": "right", "move": 2 }));
    assert_eq!(moved.reach(), Reach::Window);

    let folder = call("settings_set", json!({ "worktreesDir": "/Users/ana/trees" }));
    assert_eq!(folder.reach(), Reach::Disk);
    let reset = call("settings_set", json!({ "worktreesDir": null }));
    assert_eq!(reset.reach(), Reach::Disk);
    let looks = call("settings_set", json!({ "appearance": "dark" }));
    assert_eq!(looks.reach(), Reach::Window);
}

#[test]
fn the_digest_moves_with_a_schema_and_not_with_its_words() {
    let today = catalog();
    let digest = digest_of(&today);

    let mut typed = today.clone();
    let tab_open = typed.iter_mut().find(|d| d.name == "tab_open").unwrap();
    tab_open.input_schema["properties"]["name"]["type"] = json!("integer");
    assert_ne!(digest_of(&typed), digest, "a field's type");

    let mut titled = today.clone();
    let tab_list = titled.iter_mut().find(|d| d.name == "tab_list").unwrap();
    let panes = &mut tab_list.output_schema["$defs"]["PaneInfo"]["properties"];
    assert!(panes["title"].is_object(), "a property called title");
    panes["title"]["type"] = json!("integer");
    assert_ne!(digest_of(&titled), digest, "a property called title is a field");

    let mut worded = today;
    for descriptor in &mut worded {
        descriptor.info.description = "Says something else.";
        descriptor.info.title = "Another title";
        reword(&mut descriptor.input_schema);
        reword(&mut descriptor.output_schema);
    }
    let tab_list = worded.iter().find(|d| d.name == "tab_list").unwrap();
    let title = &tab_list.output_schema["$defs"]["PaneInfo"]["properties"]["title"];
    assert_eq!(title["description"], "Said otherwise.", "reworded at depth");
    assert_eq!(digest_of(&worded), digest);
}

/// Every description, title and examples keyword at every depth said otherwise; a property
/// of one of those names is a schema, an object, and stays.
fn reword(schema: &mut Map<String, Value>) {
    for (key, value) in schema.iter_mut() {
        match (key.as_str(), &*value) {
            ("description" | "title", Value::String(_)) => *value = json!("Said otherwise."),
            ("examples", Value::Array(_)) => *value = json!(["another"]),
            _ => reword_within(value),
        }
    }
}

fn reword_within(value: &mut Value) {
    match value {
        Value::Object(map) => reword(map),
        Value::Array(items) => items.iter_mut().for_each(reword_within),
        _ => {}
    }
}
