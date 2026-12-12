//! The Environment panel's words (`docs/cloud.md` 6.3): what it says in each of its states, its
//! container being made, its agent at work, and what's known so far; what's written section by
//! section, or that a project needs nothing; which worktree has it; and what **Send to Agent**
//! says.

use std::collections::BTreeMap;

use koyo_agent::protocol::ids::ThreadId;
use koyo_git::Head;
use koyo_workspace_control::{
    ComposeService, ContainerState, Count, Dependency, Environment, KoyoYml, Nix, Package, Pace,
    Part, ProjectPart, Save, SaveFailure, SaveStep, Written,
};

use super::shown::{Row, Section, Shown};
use super::{Agent, Merge, Offer, Said, Setup, said, sets_up, to_agent};
use crate::checklist::{Line, Mark};

/// When the panel's words are read, in seconds since 1970.
const NOW: u64 = 1_781_000_000;

fn written() -> Written {
    let package = |name: &str, version: Option<&str>| Package {
        name: name.into(),
        version: version.map(Into::into),
    };
    Written {
        tree: Some("4b825dc6".into()),
        nix: Nix {
            nixpkgs: Part::Read("nixos-26.11".into()),
            packages: Part::Read(vec![package("nodejs", Some("22.11.0")), package("pnpm", None)]),
        },
        dependencies: Part::Read(vec![Dependency {
            manager: "pnpm".into(),
            lockfile: "pnpm-lock.yaml".into(),
        }]),
        services: Part::Read(vec![
            ComposeService {
                name: "db".into(),
                image: Some("postgres:16".into()),
                ports: vec!["5432".into(), "5433".into()],
            },
            ComposeService {
                name: "worker".into(),
                image: None,
                ports: Vec::new(),
            },
        ]),
        yml: Part::Read(KoyoYml {
            install: Some("pnpm install --frozen-lockfile".into()),
            start: None,
            processes: BTreeMap::from([
                ("web".into(), "pnpm dev".into()),
                ("worker".into(), "pnpm worker".into()),
            ]),
        }),
    }
}

/// What's known of the project before the agent wrote anything: its dependencies and services.
fn project_s_own() -> Written {
    let all = written();
    Written {
        dependencies: all.dependencies,
        services: all.services,
        ..Written::default()
    }
}

fn agent(working: bool) -> Agent {
    Agent {
        thread: ThreadId("setup".into()),
        working,
    }
}

/// The setup with its container made, its agent at work when `working`.
fn setup(working: bool) -> Setup {
    Setup {
        making: false,
        agent: Some(agent(working)),
    }
}

fn named<'a>(name: &'a str, detail: Option<&str>) -> Row<'a> {
    Row::Named {
        name,
        detail: detail.map(Into::into),
    }
}

fn section<'a>(heading: &'static str, rows: Vec<Row<'a>>) -> Section<'a> {
    Section { heading, rows }
}

#[test]
fn each_state_says_what_the_panel_says() {
    let environment = |written: Written, save| Environment { written, save };
    let says = |environment: &Environment, setup: &Setup| {
        let Said {
            working,
            checklist,
            sentence,
            output,
            offer,
            ..
        } = said(environment, (setup, &Merge::default()), "monorepo", NOW);
        (working, checklist, sentence, output.map(str::to_owned), offer)
    };
    let words = |said: &str| Some(said.to_owned());
    let none = Vec::new;

    let nothing = environment(Written::default(), Save::Unsaved);
    let made = Setup {
        making: true,
        agent: Some(agent(false)),
    };
    let making = (words("Making monorepo's container"), none(), None, None, None);
    assert_eq!(says(&nothing, &made), making, "its container being made");

    let own = environment(project_s_own(), Save::Unsaved);
    let setting_up = (words("Setting up monorepo's environment"), none(), None, None, None);
    assert_eq!(says(&own, &setup(true)), setting_up, "the agent at work");
    let unsaved = environment(written(), Save::Unsaved);
    assert_eq!(says(&unsaved, &setup(true)), setting_up, "written, the agent still at work");
    let done = (None, none(), None, None, Some(Offer::Save));
    assert_eq!(says(&unsaved, &setup(false)), done, "the agent done");
    let unsavable = (None, none(), None, None, None);
    assert_eq!(says(&own, &setup(false)), unsavable, "no koyo.yml to save");

    let saved = environment(written(), Save::Saved);
    let merge = words("Saved on koyo/environment. Merge it to use it everywhere.");
    assert_eq!(says(&saved, &setup(false)), (None, none(), merge, None, None), "saved");
    assert_eq!(Offer::Save.label(), "Save");
    assert_eq!(Offer::SendToAgent.label(), "Send to Agent");
}

/// The headings of the sections the panel shows of `written` while its agent works.
fn headings(written: Written) -> Vec<&'static str> {
    let environment = Environment {
        written,
        save: Save::Unsaved,
    };
    match said(&environment, (&setup(true), &Merge::default()), "monorepo", NOW).written {
        Shown::Sections(sections) => sections.iter().map(|section| section.heading).collect(),
        Shown::Nothing(said) => panic!("{said}"),
    }
}

#[test]
fn while_the_agent_works_each_section_shows_as_soon_as_it_s_known() {
    assert_eq!(headings(Written::default()), Vec::<&str>::new(), "nothing known yet");
    let own = ["Dependencies", "Services"];
    assert_eq!(headings(project_s_own()), own, "nothing written yet");
    let nix = Written {
        nix: written().nix,
        ..project_s_own()
    };
    assert_eq!(headings(nix), ["Nix", "Dependencies", "Services"], "its flake written too");
    let yml = ["Nix", "Dependencies", "Services", "Install", "Processes"];
    assert_eq!(headings(written()), yml, "its koyo.yml too");
}

#[test]
fn what_s_written_shows_section_by_section_each_row_a_name_then_what_it_is() {
    let environment = Environment {
        written: written(),
        save: Save::Unsaved,
    };
    let sections = vec![
        section("Nix", vec![
            named("nixpkgs", Some("nixos-26.11")),
            named("nodejs", Some("22.11.0")),
            named("pnpm", None),
        ]),
        section("Dependencies", vec![named("pnpm", Some("pnpm-lock.yaml"))]),
        section("Services", vec![
            named("db", Some("postgres:16 · 5432, 5433")),
            named("worker", None),
        ]),
        section("Install", vec![Row::Code("pnpm install --frozen-lockfile")]),
        section("Processes", vec![
            named("web", Some("pnpm dev")),
            named("worker", Some("pnpm worker")),
        ]),
    ];
    let shown = said(&environment, (&setup(false), &Merge::default()), "monorepo", NOW).written;
    assert_eq!(shown, Shown::Sections(sections), "no start written, so no Start");

    let mut unread = written();
    unread.nix.packages = Part::Unread {
        why: "nix eval exited with 1".into(),
    };
    unread.dependencies = Part::Read(Vec::new());
    unread.yml = Part::Unread {
        why: ".koyo/koyo.yml doesn't read: unknown field `build`".into(),
    };
    let environment = Environment {
        written: unread,
        save: Save::Unsaved,
    };
    let sections = vec![
        section("Nix", vec![
            named("nixpkgs", Some("nixos-26.11")),
            Row::Unread("nix eval exited with 1"),
        ]),
        section("Services", vec![
            named("db", Some("postgres:16 · 5432, 5433")),
            named("worker", None),
        ]),
        section("koyo.yml", vec![Row::Unread(
            ".koyo/koyo.yml doesn't read: unknown field `build`",
        )]),
    ];
    let shown = said(&environment, (&setup(false), &Merge::default()), "monorepo", NOW).written;
    assert_eq!(shown, Shown::Sections(sections), "no dependencies, so no Dependencies");
}

#[test]
fn a_project_that_needs_nothing_says_so_in_one_line_and_offers_save() {
    let mut nothing = written();
    nothing.nix.packages = Part::Read(Vec::new());
    nothing.dependencies = Part::Read(Vec::new());
    nothing.services = Part::Read(Vec::new());
    nothing.yml = Part::Read(KoyoYml {
        install: None,
        start: None,
        processes: BTreeMap::new(),
    });
    let environment = |written: &Written| Environment {
        written: written.clone(),
        save: Save::Unsaved,
    };
    let needs_nothing = environment(&nothing);
    let said_of = said(&needs_nothing, (&setup(false), &Merge::default()), "monorepo", NOW);
    let line = "monorepo needs nothing installed or started.".to_owned();
    assert_eq!(said_of.written, Shown::Nothing(line));
    assert_eq!(said_of.offer, Some(Offer::Save));

    let mut started = nothing.clone();
    if let Part::Read(yml) = &mut started.yml {
        yml.start = Some("pnpm dev".into());
    }
    let start = environment(&started);
    let only_start = Shown::Sections(vec![Section {
        heading: "Start",
        rows: vec![Row::Code("pnpm dev")],
    }]);
    let said_of = said(&start, (&setup(false), &Merge::default()), "monorepo", NOW);
    assert_eq!(said_of.written, only_start, "Nix with no packages has nothing in it");

    let mut serving = environment(&nothing);
    if let Part::Read(yml) = &mut serving.written.yml {
        yml.processes = BTreeMap::from([("web".into(), "pnpm dev".into())]);
    }
    let only_processes = Shown::Sections(vec![Section {
        heading: "Processes",
        rows: vec![named("web", Some("pnpm dev"))],
    }]);
    let said_of = said(&serving, (&setup(false), &Merge::default()), "monorepo", NOW);
    assert_eq!(said_of.written, only_processes, "a process is something to run");
}

/// What the panel says of `save`, of what's written, its agent done: its lines, what's said
/// under them, the output it shows and what it offers.
fn says(save: Save) -> (Vec<Line>, Option<String>, Option<String>, Option<Offer>) {
    let environment = Environment {
        written: written(),
        save,
    };
    let Said {
        checklist,
        sentence,
        output,
        offer,
        ..
    } = said(&environment, (&setup(false), &Merge::default()), "monorepo", NOW);
    (checklist, sentence, output.map(str::to_owned), offer)
}

/// A save under way at `step`, after the steps `done`.
fn under_way(done: &[SaveStep], step: SaveStep) -> Save {
    Save::Saving {
        done: done.to_vec(),
        step,
        pace: pace(NOW),
    }
}

/// A save that failed at `step`, after the steps `done`, by the project's part `part`, which
/// ended as `detail` says after printing `output`.
fn failed_by(
    done: &[SaveStep],
    step: SaveStep,
    (part, detail, output): (ProjectPart, &str, &str),
) -> Save {
    Save::Failed {
        done: done.to_vec(),
        step,
        failure: SaveFailure::Project {
            part,
            detail: detail.to_owned(),
            output: output.to_owned(),
        },
    }
}

#[test]
fn a_save_says_each_step_it_took_and_the_one_it_s_at_or_failed_at_one_line_each() {
    let made = [SaveStep::Environment, SaveStep::Container];
    let lines = vec![
        Line::marked(Mark::Done, "Building the environment"),
        Line::marked(Mark::Done, "Trying it in a fresh container"),
        Line::marked(Mark::Working, "Installing"),
    ];
    let saving = under_way(&made, SaveStep::Install);
    assert_eq!(says(saving), (lines, None, None, None), "being saved, at install");
    let container = vec![Line::marked(Mark::Working, "Trying it in a fresh container")];
    let found = under_way(&[], SaveStep::Container);
    assert_eq!(says(found).0, container, "an environment the server has isn't said");
    let environment = vec![Line::marked(Mark::Working, "Building the environment")];
    let building = under_way(&[], SaveStep::Environment);
    assert_eq!(says(building).0, environment, "one the server hasn't is said first");
    let saving_on = under_way(&[SaveStep::Container, SaveStep::Start], SaveStep::Branch);
    let branch = vec![
        Line::marked(Mark::Done, "Trying it in a fresh container"),
        Line::marked(Mark::Done, "Starting"),
        Line::marked(Mark::Working, "Saving on koyo/environment"),
    ];
    assert_eq!(says(saving_on).0, branch, "a step it needn't take isn't said");

    let output = "ERR_PNPM_NO_LOCKFILE";
    let install = (ProjectPart::Install, "install exited with 1", output);
    let failed = failed_by(&made, SaveStep::Install, install);
    let lines = vec![
        Line::marked(Mark::Done, "Building the environment"),
        Line::marked(Mark::Done, "Trying it in a fresh container"),
        Line::marked(Mark::Failed, "Installing"),
        Line::said("Couldn't make the environment: install failed."),
    ];
    let send = Some(Offer::SendToAgent);
    let said_of = (lines, None, Some(output.to_owned()), send.clone());
    assert_eq!(says(failed), said_of, "the save failed at install");

    let output = "cl-11d-04 install broken";
    let install = (ProjectPart::Install, "install exited with 3", output);
    let broken = failed_by(&[], SaveStep::Environment, install);
    let lines = vec![
        Line::marked(Mark::Failed, "Building the environment"),
        Line::said("Couldn't make the environment: install failed."),
    ];
    let said_of = (lines, None, Some(output.to_owned()), send.clone());
    assert_eq!(says(broken), said_of, "install failed as the environment was built");

    let koyo = Save::Failed {
        done: Vec::new(),
        step: SaveStep::Container,
        failure: SaveFailure::Koyo {
            why: "unable to auto-detect email address (got 'koyo@store-environment.(none)')"
                .to_owned(),
        },
    };
    let lines = vec![
        Line::marked(Mark::Failed, "Trying it in a fresh container"),
        Line::said(
            "Couldn't make the environment: unable to auto-detect email address (got \
             'koyo@store-environment.(none)').",
        ),
    ];
    assert_eq!(says(koyo), (lines, None, None, None), "Koyo's own work failed");

    let start = (ProjectPart::Start, "start exited with 1", "");
    let silent = failed_by(&made, SaveStep::Start, start);
    let (_, _, output, offer) = says(silent);
    assert_eq!((output, offer), (None, send), "the project's start failed saying nothing");
}

/// A step under way since `since`, nothing counted of it, the last times saying nothing.
fn pace(since: u64) -> Pace {
    Pace {
        since,
        count: None,
        takes: None,
        after: None,
    }
}

#[test]
fn the_step_under_way_says_how_long_it_s_taken_what_s_left_and_how_much_is_done() {
    let saving = |step, count| Environment {
        written: written(),
        save: Save::Saving {
            done: vec![SaveStep::Container],
            step,
            pace: Pace {
                count,
                takes: Some(180),
                after: Some(150),
                ..pace(NOW)
            },
        },
    };
    let installing = saving(SaveStep::Install, None);
    let says = |environment, now| said(environment, (&setup(false), &Merge::default()), "monorepo", now);
    let tried = Line::marked(Mark::Done, "Trying it in a fresh container");
    let at = Line::marked(Mark::Working, "Installing");
    let first = says(&installing, NOW);
    assert_eq!(first.checklist, [tried.clone(), at.clone()], "its first second");
    let later = says(&installing, NOW + 102);
    let left = Some("1m 42s · about 4 min left".to_owned());
    assert_eq!(later.checklist, [tried, at.beside(left)]);
    assert_eq!(later.count, None, "install counts nothing");
    let pulled = Count { done: 1_279_187, of: 1_785_759 };
    let pulling = saving(SaveStep::Services, Some(pulled));
    assert_eq!(says(&pulling, NOW + 102).count, Some(pulled), "Compose counts");
}

#[test]
fn saved_it_offers_to_merge_into_the_default_branch_then_says_merging_then_merged() {
    let saved = Environment {
        written: written(),
        save: Save::Saved,
    };
    let says = |merge: Merge| {
        let Said {
            sentence,
            doing,
            offer,
            ..
        } = said(&saved, (&setup(false), &merge), "monorepo", NOW);
        (sentence, doing, offer)
    };
    let saved_on = Some("Saved on koyo/environment. Merge it to use it everywhere.".to_owned());
    assert_eq!(says(Merge::default()), (saved_on.clone(), None, None), "before git named it");
    let into = |merging, merged| Merge {
        into: Some("main".to_owned()),
        merging,
        merged,
    };
    let offered = Some(Offer::Merge {
        into: "main".to_owned(),
    });
    assert_eq!(says(into(false, false)), (saved_on.clone(), None, offered.clone()));
    assert_eq!(offered.map(|offer| offer.label()).as_deref(), Some("Merge into main"));
    let merging = Some("Merging".to_owned());
    assert_eq!(says(into(true, false)), (saved_on, merging, None), "in the offer's place");
    let merged = Some("Merged into main. Push main to use it on your other devices.".to_owned());
    assert_eq!(says(into(false, true)), (merged, None, None));
}

#[test]
fn send_to_agent_says_what_failed_and_the_output_as_it_printed_it() {
    assert_eq!(
        to_agent("install exited with 1", "npm ERR! missing: pg@8"),
        "Saving the environment failed: install exited with 1.\n\n```\nnpm ERR! missing: pg@8\n```"
    );
    assert_eq!(
        to_agent("start exited with 2", "see ```this```"),
        "Saving the environment failed: start exited with 2.\n\n````\nsee ```this```\n````",
        "fenced longer than any run of backticks in it"
    );
}

#[test]
fn a_worktree_in_cloud_on_koyo_environment_has_the_panel() {
    let running = Some(&ContainerState::Running);
    let on = |branch: &str| Head::Branch(branch.to_owned());
    assert!(sets_up(running, &on("koyo/environment")));
    assert!(!sets_up(running, &on("fix-login")), "another worktree in Cloud");
    assert!(!sets_up(None, &on("koyo/environment")), "a folder on that branch");
}
