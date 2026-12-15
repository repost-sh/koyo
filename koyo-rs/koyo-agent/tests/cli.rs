//! The shapes a CLI chat's values take as the app keeps them and a chat's CLI reads them: the
//! refusal, and what a side that says less than this build knows reads as; and a CLI chat's
//! summary as the host tells it.

use koyo_agent::cli::{CliChatState, CliChatSummary, Launch};
use koyo_agent::convert::events::threads_event;
use koyo_agent::events::Event;
use koyo_agent::ids::CliChatId;
use koyo_agent::methods::{Machine, Preferences, ProviderStatus};
use koyo_agent::model::Beside;
use koyo_proto::chat::v1 as pb;
use serde_json::json;

#[test]
fn a_refused_launch_reads_with_its_words() {
    let refused = json!({ "state": "refused", "message": "Claude Code isn't installed." });
    let read: Launch = serde_json::from_value(refused.clone()).unwrap();
    assert_eq!(
        read,
        Launch::Refused {
            message: "Claude Code isn't installed.".into()
        }
    );
    assert_eq!(serde_json::to_value(read).unwrap(), refused);
}

#[test]
fn preferences_that_say_nothing_of_instructions_or_clis_leave_both_as_they_come() {
    let told = json!({ "defaultMode": null, "koyoTools": false });
    let read: Preferences = serde_json::from_value(told).unwrap();
    assert_eq!(read, Preferences::default());
    assert!(read.instructions);
    assert!(read.cli.is_empty());
}

#[test]
fn a_machine_file_that_says_nothing_leaves_every_program_where_its_installer_put_it() {
    let read: Machine = serde_json::from_value(json!({})).unwrap();
    assert_eq!(read, Machine::default());
    assert_eq!(read.claude_path, None);
    assert!(read.cli.is_empty());
}

#[test]
fn a_status_that_says_nothing_of_a_cli_has_none() {
    let status = json!({
        "provider": "gemini",
        "state": "ready",
        "executable": "/usr/local/bin/gemini",
        "version": null,
        "account": null,
        "message": null,
    });
    let read: ProviderStatus = serde_json::from_value(status).unwrap();
    assert_eq!(read.cli, None);
}

#[test]
fn a_cli_chats_summary_is_an_event_of_its_own() {
    let chat = CliChatId::fresh();
    let summary = CliChatSummary {
        chat,
        provider: "claude".into(),
        state: CliChatState::Working,
        title: None,
        said: None,
        beside: Beside {
            subagents: 1,
            tasks: 2,
        },
    };
    let told = threads_event(Event::CliSummary(summary.clone())).unwrap();
    assert!(
        matches!(&told.kind, Some(pb::threads_event::Kind::CliSummary(_))),
        "{told:?}"
    );
    assert_eq!(Event::try_from(told).unwrap(), Event::CliSummary(summary));
}
