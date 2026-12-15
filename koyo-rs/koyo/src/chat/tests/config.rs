//! What the host hears of Koyo's settings for the agents: the person's preferences, which any
//! host is told, and this machine's settings, which only its own host reads, from its folder.

use gpui_kit::TestAppContext;
use koyo_agent::cli::{CliMachine, CliPreferences};
use koyo_agent::harness::Harness;
use koyo_agent::ids::ThreadId;
use koyo_agent::methods::{Machine, Preferences};
use koyo_agent::model::{Effort, Mode};
use serde_json::json;

use super::chats_of;
use super::stand_in::{Reply, StandIn, until};
use crate::chat::Chats;
use crate::settings;
use crate::test_support::{repo, shell_with};

#[gpui_kit::test]
fn the_client_keeps_the_preferences_from_the_start_and_as_they_change(cx: &mut TestAppContext) {
    let root = repo("config", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let chats = chats_of(&shell, cx);
    let told = |cx: &mut TestAppContext| {
        chats.read_with(cx, |chats, _| chats.told_preferences.clone())
    };

    assert_eq!(
        told(cx),
        Some(Preferences {
            koyo_tools: true,
            progress: true,
            ..Preferences::default()
        })
    );

    cx.update(|cx| settings::update(cx, |settings| settings.chat_mode = Some(Mode::Ask)));
    assert_eq!(
        told(cx).and_then(|told| told.default_mode),
        Some(Mode::Ask)
    );

    cx.update(|cx| settings::update(cx, |settings| settings.koyo_tools = false));
    assert_eq!(told(cx).map(|told| told.koyo_tools), Some(false));

    cx.update(|cx| settings::update(cx, |settings| settings.chat_progress = false));
    assert_eq!(told(cx).map(|told| told.progress), Some(false));
}

#[gpui_kit::test]
fn this_machines_settings_go_to_its_hosts_folder_and_its_cli_choices_to_both_halves(
    cx: &mut TestAppContext,
) {
    let root = repo("config-machine", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let host = StandIn::start("config-machine-host", |_| Reply::of(json!({})));
    let chats = chats_of(&shell, cx);
    let written = koyo_daemon::agent_host::machine_file(&host.dir);
    let read = move || -> Option<Machine> {
        serde_json::from_slice(&std::fs::read(&written).ok()?).ok()
    };
    cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.claude_path = Some("/opt/claude/bin/claude".into());
            let claude = settings.chat_cli_mut(Harness::Claude);
            claude.cli.model = Some("opus".into());
            claude.cli.effort = Some(Effort::High);
            claude.cli.arguments = vec!["--verbose".into()];
            claude.cli.environment.insert("A".into(), "one".into());
        });
    });

    chats.update(cx, |chats, cx| chats.use_own(host.own(), cx));
    until(cx, "the machine's settings are written", |_| read().is_some());

    let machine = read().unwrap();
    assert_eq!(machine.claude_path.as_deref(), Some("/opt/claude/bin/claude"));
    let cli = CliMachine {
        arguments: vec!["--verbose".into()],
        environment: [("A".into(), "one".into())].into(),
    };
    assert_eq!(machine.cli.get("claude"), Some(&cli));
    let preferences = chats.read_with(cx, |chats, _| chats.told_preferences.clone().unwrap());
    let chose = CliPreferences {
        model: Some("opus".into()),
        effort: Some(Effort::High),
        mode: None,
    };
    assert_eq!(preferences.cli.get("claude"), Some(&chose));
    assert!(host.methods().is_empty(), "no host is started for the settings");

    chats.update(cx, Chats::connect);
    until(cx, "the host is reached", |cx| {
        chats.read_with(cx, |chats, _| chats.knows(&ThreadId("none".into())).is_some())
    });
    assert_eq!(host.methods()[..2], ["ReloadMachine", "SetPreferences"]);
    cx.update(|cx| settings::update(cx, |settings| settings.claude_path = None));
    until(cx, "the host reads the machine's settings again", |_| {
        host.methods()
            .iter()
            .filter(|method| *method == "ReloadMachine")
            .count()
            == 2
    });
    assert_eq!(read().unwrap().claude_path, None);
    assert_eq!(
        host.of("SetPreferences").len(),
        1,
        "the preferences didn't change"
    );
}
