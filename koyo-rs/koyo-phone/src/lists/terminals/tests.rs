use koyo_chat_api::activity::{Activity, Attention};
use koyo_chat_api::cli::{CliChatState, CliChatSummary};
use koyo_chat_api::ids::CliChatId;
use koyo_chat_api::model::Beside;
use koyo_pool_api::DeviceId;
use koyo_term_api::{Event, EventKind, Handle, Status, TerminalSummary};

use super::OnHosts;
use crate::fixtures;
use crate::update::ListedTerminal;

/// The host whose terminals these are.
fn mac() -> DeviceId {
    fixtures::hosts().0
}

/// What's kept of the host once it listed `terminals`.
fn followed(terminals: Vec<TerminalSummary>) -> OnHosts {
    let mut on_hosts = OnHosts::default();
    on_hosts.asking(mac());
    assert!(on_hosts.landed(mac(), Some(terminals)));
    on_hosts
}

fn terminal(handle: &str, chat: Option<&str>) -> TerminalSummary {
    fixtures::terminal(handle, None, chat)
}

/// What the daemon says of `handle` as of `version`.
fn said(handle: &str, version: u64, kind: EventKind) -> Event {
    Event {
        handle: Handle(handle.into()),
        version,
        kind,
    }
}

fn status(handle: &str, version: u64, (status, reason): (Status, &str)) -> Event {
    let reason = reason.into();
    said(
        handle,
        version,
        EventKind::Status {
            status,
            reason,
            progress: None,
        },
    )
}

/// The terminals `on_hosts` lists of the host.
fn listed(on_hosts: &OnHosts) -> Vec<&ListedTerminal> {
    let listed = on_hosts.listed.get(&mac()).expect("the terminals are followed");
    listed.iter().map(AsRef::as_ref).collect()
}

/// Their handles.
fn handles(on_hosts: &OnHosts) -> Vec<&str> {
    let listed = listed(on_hosts).into_iter();
    listed.map(|terminal| terminal.summary.record.handle.0.as_str()).collect()
}

/// What goes on in each.
fn going_on(on_hosts: &OnHosts) -> Vec<Activity> {
    listed(on_hosts).into_iter().map(|terminal| terminal.activity).collect()
}

#[test]
fn a_terminal_that_waits_for_the_person_says_so_until_it_goes_on() {
    let mut on_hosts = followed(vec![terminal("shell", None)]);
    assert!(on_hosts.heard(mac(), &status("shell", 2, (Status::NeedsInput, "bell"))));
    assert_eq!(going_on(&on_hosts)[0].attention, Some(Attention::NeedsYou));
    assert!(!on_hosts.heard(mac(), &status("shell", 3, (Status::NeedsInput, "bell"))), "as it was");
    let another = status("another", 4, (Status::NeedsInput, "bell"));
    assert!(!on_hosts.heard(mac(), &another), "not listed");
    assert!(on_hosts.heard(mac(), &status("shell", 5, (Status::Prompt, "prompt"))));
    assert_eq!(going_on(&on_hosts), [Activity::default()]);
}

#[test]
fn a_chats_terminal_says_what_its_cli_does_for_as_long_as_it_runs() {
    let mut on_hosts = followed(vec![terminal("cli", Some("c1"))]);
    on_hosts.heard(mac(), &status("cli", 2, (Status::NeedsInput, "bell")));
    assert_eq!(going_on(&on_hosts), [Activity::default()], "the daemon can only guess");
    let beside = Beside {
        subagents: 2,
        tasks: 1,
    };
    let said = CliChatSummary {
        chat: CliChatId("c1".into()),
        provider: "claude".into(),
        state: CliChatState::NeedsYou,
        title: None,
        said: None,
        beside,
    };
    assert!(on_hosts.cli_said(mac(), |cli| drop(cli.insert("c1".into(), said))));
    let activity = going_on(&on_hosts)[0];
    assert_eq!((activity.work.turn, activity.work.beside), (false, beside));
    assert_eq!(activity.attention, Some(Attention::NeedsYou));
    on_hosts.heard(mac(), &status("cli", 3, (Status::Exited, "exited 0")));
    assert_eq!(going_on(&on_hosts), [Activity::default()]);
}

/// A terminal's title, as its program sets it, is taken in where it's kept, without the
/// terminals listed again, so the home calls it as the Mac does: its title, else what it runs.
#[test]
fn a_title_is_taken_in_without_listing_the_terminals_again() {
    let mut on_hosts = followed(vec![terminal("shell", None)]);
    let titled = |version, title: Option<&str>| {
        let title = title.map(str::to_owned);
        said("shell", version, EventKind::Title { title })
    };
    let shown = |on_hosts: &OnHosts| listed(on_hosts)[0].title.clone();
    assert_eq!(shown(&on_hosts), "shell", "what it runs");
    assert!(on_hosts.heard(mac(), &titled(2, Some("vim notes.md"))));
    assert_eq!(shown(&on_hosts), "vim notes.md");
    assert!(!on_hosts.heard(mac(), &titled(3, Some("vim notes.md"))), "as it was");
    assert!(on_hosts.heard(mac(), &titled(4, None)));
    assert_eq!(shown(&on_hosts), "shell", "its title gone, what it runs");
}

/// A terminal opened or closed is taken in where the terminals are kept, without them listed
/// again, and an event of a terminal older than what the list said of it changes nothing.
#[test]
fn a_terminal_opened_or_closed_is_taken_in_and_an_older_event_is_left() {
    let mut on_hosts = followed(vec![terminal("shell", None)]);
    let mut opened = terminal("server", None).record;
    opened.version = 7;
    let terminal = Box::new(opened);
    assert!(on_hosts.heard(mac(), &said("server", 7, EventKind::Opened { terminal })));
    assert_eq!(handles(&on_hosts), ["shell", "server"]);
    assert!(!on_hosts.heard(mac(), &status("server", 6, (Status::NeedsInput, "bell"))), "older");
    assert_eq!(going_on(&on_hosts)[1], Activity::default());
    assert!(on_hosts.heard(mac(), &said("shell", 8, EventKind::Closed)));
    assert_eq!(handles(&on_hosts), ["server"]);
}

/// A chat's CLI turning its spinner retitles its terminal each tick, which changes nothing the
/// home shows, so the home isn't made again for it: its title is the same without the mark.
#[test]
fn a_chats_spinner_turning_changes_nothing_the_home_shows() {
    let mut on_hosts = followed(vec![terminal("cli", Some("c1"))]);
    let titled = |version, title: &str| {
        let title = Some(title.to_owned());
        said("cli", version, EventKind::Title { title })
    };
    assert!(on_hosts.heard(mac(), &titled(2, "⠂ Fix the build")));
    assert!(!on_hosts.heard(mac(), &titled(3, "⠐ Fix the build")), "a tick");
    assert!(!on_hosts.heard(mac(), &titled(4, "✳ Fix the build")), "at rest");
    assert_eq!(listed(&on_hosts)[0].title, "Fix the build");
}

/// What the daemon says while a list is under way is taken in again once it lands, after it: a
/// terminal opened since the list was made is kept, and what the list says already, as of a later
/// version, stays as it says.
#[test]
fn what_is_heard_while_a_list_is_under_way_is_taken_in_after_it() {
    let mut on_hosts = followed(Vec::new());
    on_hosts.asking(mac());
    let mut opened = terminal("server", None).record;
    opened.version = 9;
    let terminal_opened = Box::new(opened);
    on_hosts.heard(mac(), &said(
        "server",
        9,
        EventKind::Opened {
            terminal: terminal_opened,
        },
    ));
    on_hosts.heard(mac(), &status("shell", 2, (Status::NeedsInput, "bell")));
    let mut shell = terminal("shell", None);
    shell.record.version = 3;
    assert!(on_hosts.landed(mac(), Some(vec![shell])));
    assert_eq!(handles(&on_hosts), ["shell", "server"]);
    assert_eq!(going_on(&on_hosts), [Activity::default(), Activity::default()], "as listed");
}
