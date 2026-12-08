//! An environment's name, and the pruning of those no worktree was made from in 30 days, against
//! a stand-in Incus that keeps what it's asked to make (`koyo_incus::testing::Model`).

use std::time::{Duration, SystemTime};

use koyo_incus::testing::{Container, Model, Program, Standin};
use koyo_incus::{Client, Config, Devices, Resources};
use serde_json::json;

use super::prune::prune;
use super::{Environments, USED, snapshot, used};
use crate::cloud::base;
use crate::cloud::prepare::ENVIRONMENTS;

const DAY: Duration = Duration::from_hours(24);

fn stopped(config: Config) -> Container {
    Container {
        status: "Stopped".to_owned(),
        profiles: vec!["koyo".to_owned()],
        config,
        devices: Devices::new(),
        source: json!(null),
        last_used_at: None,
        snapshots: Vec::new(),
    }
}

#[test]
fn an_environment_is_named_after_its_project_its_koyo_tree_and_the_base_s_recipe() {
    let tree = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    let recipe = base::recipe();
    assert_eq!(recipe.len(), 12);
    assert_eq!(snapshot::name("monorepo", tree), format!("monorepo-4b825dc642cb-{recipe}"));
    let long = snapshot::name("The Very Long Project Name Of Someone's", tree);
    assert_eq!(long, format!("the-very-long-project-name-of-4b825dc642cb-{recipe}"));
    assert!(long.len() <= 63, "{long}");
}

#[test]
fn an_environment_no_worktree_was_made_from_in_30_days_is_pruned_unless_it_is_in_use() {
    let resources = Resources {
        cores: 4,
        memory: 8 << 30,
    };
    let model = Model::new("6.0.4", resources, |_| Program::exits(0));
    let standin = Standin::model("environments-pruned", &model).unwrap();
    let client = Client::new(&standin.socket, ENVIRONMENTS);
    client.ensure_project(&Config::new()).unwrap();
    let now = SystemTime::now();
    for (name, age) in [("old", 31), ("recent", 29), ("busy", 40)] {
        model.add_instance(ENVIRONMENTS, name, stopped(Config::new()));
        used(&client, name, now - DAY * age).unwrap();
    }
    model.add_instance(ENVIRONMENTS, &base::name(), stopped(Config::new()));
    let environments = Environments::default();
    let busy = environments.lock("busy");
    let held = busy.lock();

    assert_eq!(prune(&client, &environments, now), ["old"]);
    let left: Vec<String> = model.instances(ENVIRONMENTS).into_keys().collect();
    let mut kept = vec![base::name(), "busy".to_owned(), "recent".to_owned()];
    kept.sort();
    assert_eq!(left, kept);
    let seconds = |at: SystemTime| {
        at.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs().to_string()
    };
    let recent = &model.instances(ENVIRONMENTS)["recent"];
    assert_eq!(recent.config.get(USED), Some(&seconds(now - DAY * 29)));

    drop(held);
    assert_eq!(prune(&client, &environments, now), ["busy"]);
}
