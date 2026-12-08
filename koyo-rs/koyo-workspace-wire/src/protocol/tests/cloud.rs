//! Cloud on a host: followed, prepared again, and said with the host's facts.

use koyo_gateway_wire::System;
use serde_json::json;

use super::{call, round_trip};
use crate::cloud::{Check, Cloud, Pool, Readiness, Step, Unready};
use crate::model::Facts;
use crate::protocol::{Request, ServerFrame};

fn cloud(readiness: Readiness) -> Cloud {
    Cloud {
        incus: Some("6.0.4".to_owned()),
        pool: Some(Pool {
            size: 280_000_000_000,
            free: 279_500_000_000,
        }),
        readiness,
    }
}

#[test]
fn cloud_is_followed_and_prepared_again_in_these_frames() {
    round_trip(
        &call(1, Request::FollowCloud),
        &json!({"type": "call", "id": 1, "op": "cloud.follow"}),
    );
    round_trip(
        &call(2, Request::PrepareCloud),
        &json!({"type": "call", "id": 2, "op": "cloud.prepare"}),
    );
    let pool = json!({"size": 280_000_000_000_u64, "free": 279_500_000_000_u64});
    let storage = Step::Storage {
        size: 280_000_000_000,
        left: 20_000_000_000,
    };
    round_trip(
        &ServerFrame::Cloud(cloud(Readiness::Preparing {
            step: Some(storage),
        })),
        &json!({"type": "cloud", "incus": "6.0.4", "pool": pool, "readiness": {
            "kind": "preparing",
            "step": {"kind": "storage", "size": 280_000_000_000_u64, "left": 20_000_000_000_u64},
        }}),
    );
    for (readiness, wire) in [
        (Readiness::Ready, json!({"kind": "ready"})),
        (
            Readiness::Preparing { step: None },
            json!({"kind": "preparing", "step": null}),
        ),
        (
            Readiness::Preparing {
                step: Some(Step::Base),
            },
            json!({"kind": "preparing", "step": {"kind": "base"}}),
        ),
        (
            Readiness::NotReady {
                reason: Unready::NoNetwork {
                    bridge: "koyobr0".to_owned(),
                    failed: Check::Address,
                },
            },
            json!({"kind": "notReady", "reason": {
                "kind": "noNetwork", "bridge": "koyobr0", "failed": "address",
            }}),
        ),
        (
            Readiness::NotReady {
                reason: Unready::NoSpace {
                    free: 12_000_000_000,
                    keeps: 20_000_000_000,
                },
            },
            json!({"kind": "notReady", "reason": {
                "kind": "noSpace", "free": 12_000_000_000_u64, "keeps": 20_000_000_000_u64,
            }}),
        ),
        (
            Readiness::NotReady {
                reason: Unready::NotLinux,
            },
            json!({"kind": "notReady", "reason": {"kind": "notLinux"}}),
        ),
    ] {
        round_trip(&readiness, &wire);
    }
}

#[test]
fn the_facts_say_the_system_and_cloud() {
    let facts = Facts {
        home: "/var/lib/koyo".into(),
        shell: "/bin/bash".into(),
        data_dir: "/var/lib/koyo/.local/share/koyo".into(),
        worktrees_dir: "/var/lib/koyo/koyo/workspaces".into(),
        worktrees_dir_chosen: false,
        waits_for_login: false,
        git: Some("2.47.3".to_owned()),
        system: System::Linux,
        cloud: Cloud {
            incus: None,
            pool: None,
            readiness: Readiness::NotReady {
                reason: Unready::NoIncus,
            },
        },
    };
    round_trip(
        &facts,
        &json!({
            "home": "/var/lib/koyo", "shell": "/bin/bash",
            "dataDir": "/var/lib/koyo/.local/share/koyo",
            "worktreesDir": "/var/lib/koyo/koyo/workspaces", "worktreesDirChosen": false,
            "waitsForLogin": false, "git": "2.47.3", "system": "Linux",
            "cloud": {"incus": null, "pool": null, "readiness": {
                "kind": "notReady", "reason": {"kind": "noIncus"},
            }},
        }),
    );
}
