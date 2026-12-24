//! The sidebar's shell side with the tabs in it (`docs/layout.md`, Sidebar): spaces shown and
//! followed, a project moved, a space deleted with its projects, and what the address bar says.

use std::path::Path;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Background, Edges, Entity, Hsla, Pixels, Point,
    TestAppContext,
};

use crate::model::{Content, Pane, Tab};
use crate::place::Seat;
use crate::test_support::dialog;
use crate::projects::MoveProjectToNewSpace;
use crate::settings::{self, Tabs};
use crate::shell::spaces::NewSpace;
use crate::shell::spaces::delete::DeleteSpace;
use crate::shell::{CloseTab, Shared, Shell};
use koyo_agent::activity::{Activity, Attention};
use koyo_agent::model::{Status, ThreadSummary};
use koyo_agent::requests::RequestKind;
use koyo_agent::work::Work;

use crate::test_support::{
    act, center_of, draw, drawn, hold, let_go, let_go_on, move_held, repo, select, shell_with,
    take_up,
};

mod address;
mod address_bar;
mod branches;
mod foot;
mod hosts;
mod mark_drag;
mod one_theme;
mod pinned;
mod pinned_closed;
mod project_fold;
mod project_keys;
mod rows;
mod scrolling;
mod slide_budget;
mod space_keys;
mod space_menu;
mod space_switch;
mod spaces;
mod switcher;
mod tab_keys;
mod tab_places;
mod tab_steps;
mod tabs;
mod unpinned;
mod unpinned_slide;

/// What's filled or edged at `at` in the frame `window` drew last, from the back.
pub(super) fn painted(
    at: Point<Pixels>,
    window: AnyWindowHandle,
    cx: &mut TestAppContext,
) -> Vec<(Background, Hsla)> {
    let quads = |window: &gpui_kit::Window| {
        let at = at.scale(window.scale_factor());
        (window.painted_quads().into_iter())
            .filter(|quad| quad.bounds.contains(&at) && quad.content_mask.bounds.contains(&at))
            .filter(|quad| {
                let edged = quad.border_widths != Edges::default();
                !quad.background.is_transparent() || (edged && quad.border_color.a > 0.)
            })
            .map(|quad| (quad.background, quad.border_color))
            .collect()
    };
    cx.update_window(window, |_, window, _| quads(window))
        .unwrap()
}

/// The shell with the tabs in the sidebar and a project for each of `names`, saved, the first
/// selected, motion reduced.
fn sidebar_shell(
    names: &[&str],
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>, Vec<std::path::PathBuf>) {
    let roots: Vec<_> = (names.iter())
        .map(|name| repo(name, &[("README.md", "hi\n")]))
        .collect();
    let refs: Vec<&Path> = roots.iter().map(std::path::PathBuf::as_path).collect();
    let (window, shell) = shell_with(&refs, cx);
    cx.update(|cx| settings::update(cx, |settings| settings.tabs = Tabs::Sidebar));
    cx.update(|cx| cx.set_reduce_motion(true));
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, Shared::save_projects);
    });
    select(&shell, &roots[0], cx);
    draw(window, cx);
    (window, shell, roots)
}

/// The selected project's folder, and the space shown.
fn shown(shell: &Entity<Shell>, cx: &TestAppContext) -> (std::path::PathBuf, usize) {
    cx.read(|cx| {
        let project = (shell.read(cx).shared.read(cx).workspace)
            .project(Win::Main)
            .unwrap()
            .first_part()
            .seat
            .path
            .clone();
        (project, settings::get(cx).space)
    })
}

use crate::model::Win;
use crate::model::tests::chat;

#[gpui_kit::test]
fn a_space_shows_the_project_it_showed_last_and_an_empty_one_hides_the_others(
    cx: &mut TestAppContext,
) {
    let (window, shell, roots) = sidebar_shell(&["sidebar-spaces-app", "sidebar-spaces-site"], cx);
    let (app, site) = (roots[0].clone(), roots[1].clone());
    assert_eq!(shown(&shell, cx), (app.clone(), 0));

    act(window, MoveProjectToNewSpace(Seat::here(&site).stand_in_key()), cx);
    assert_eq!(
        shown(&shell, cx),
        (site.clone(), 1),
        "the project's shown in its new space"
    );
    cx.read(|cx| {
        let spaces = &settings::get(cx).spaces;
        assert_eq!(spaces[0].projects, vec![Seat::here(&app).stand_in_key()]);
        assert_eq!(spaces[1].projects, vec![Seat::here(&site).stand_in_key()]);
    });

    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.show_space(0, cx));
    });
    cx.run_until_parked();
    assert_eq!(shown(&shell, cx), (app, 0));

    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, _| {
            shared
                .workspace
                .branch_mut(Win::Main)
                .unwrap()
                .push(chat("hidden"), Win::Main);
        });
    });
    act(window, NewSpace, cx);
    let hidden = cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace)
            .project(Win::Main)
            .is_none()
    });
    assert!(
        hidden,
        "an empty space shows no project, so none of another space's tabs"
    );
    assert_eq!(cx.read(|cx| settings::get(cx).space), 2);
    let tabs = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            shell.read(cx).shared.read(cx).workspace.projects[0].branches[0]
                .tabs()
                .len()
        })
    };
    let before = tabs(cx);
    act(window, CloseTab, cx);
    assert_eq!(
        tabs(cx),
        before,
        "⌘W has no tab to close while no project is shown"
    );

    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            let site = shared.workspace.project_at(&Seat::here(&site)).unwrap();
            shared.workspace.select_project(Some(site));
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert_eq!(shown(&shell, cx), (site, 1));
}

#[gpui_kit::test]
fn deleting_a_space_can_take_its_projects_out_of_koyo(cx: &mut TestAppContext) {
    let (window, shell, roots) = sidebar_shell(&["sidebar-delete-app", "sidebar-delete-site"], cx);
    let listed: Vec<&Path> = roots.iter().map(std::path::PathBuf::as_path).collect();
    let worktrees = crate::test_support::scratch("sidebar-delete-worktrees");
    crate::workspace_service::stand_in::serve_here("sidebar-delete", &listed, &worktrees, cx);
    crate::workspace_service::stand_in::listed_by_service(&shell, cx);
    let [app, site] = [&roots[0], &roots[1]].map(|root| {
        cx.read(|cx| {
            let workspace = &shell.read(cx).shared.read(cx).workspace;
            let at = workspace.project_at(&Seat::here(root)).expect("listed by the service");
            workspace.projects[at].key.clone()
        })
    });
    act(window, MoveProjectToNewSpace(site), cx);
    let made = cx.read(|cx| settings::get(cx).shown_space_id());
    act(window, crate::shell::spaces::DeleteSpace(made), cx);
    let (dialog_window, asked) = dialog::<DeleteSpace>(cx).expect("it asks first");
    (cx.update_window(dialog_window, |_, window, cx| {
        asked.update(cx, |asked, cx| {
            asked.remove = true;
            asked.delete(window, cx);
        });
    }))
    .unwrap();
    cx.run_until_parked();
    let host = cx.read(|cx| crate::hosts::Hosts::global(cx).this().workspace().cloned().unwrap());
    let listed = host.client().unwrap().projects().unwrap();
    let kept: Vec<_> = listed.into_iter().map(|project| project.path).collect();
    assert_eq!(kept, [roots[0].clone()], "the host's list without it");
    cx.read(|cx| {
        let settings = settings::get(cx);
        assert_eq!(settings.spaces.len(), 1);
        assert_eq!(settings.spaces[0].projects, std::slice::from_ref(&app));
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        assert_eq!(workspace.projects.len(), 1);
        assert_eq!(workspace.projects[0].key, app);
    });
    assert_eq!(shown(&shell, cx), (roots[0].clone(), 0));
}

/// What the address bar says.
pub(super) fn said(shell: &Entity<Shell>, cx: &TestAppContext) -> String {
    cx.read(|cx| {
        let shell = shell.read(cx);
        super::address::said(
            shell,
            shell.shared.read(cx).shown_page(shell.win).as_ref(),
            cx,
        )
        .0
        .to_string()
    })
}

/// The chats' host says of chat `id`, of the checkout at `cwd`, that it's at `status`, waiting
/// on the person for `needs` or not, with something they haven't read or not.
fn hear(
    shell: &Entity<Shell>,
    (id, cwd): (&str, &Path),
    (status, needs, unread): (Status, Option<RequestKind>, bool),
    cx: &mut TestAppContext,
) {
    let summary = ThreadSummary {
        status,
        needs,
        unread,
        ..crate::chat::tests::summary(id, cwd, "A chat", true)
    };
    crate::chat::tests::tell(shell, summary, cx);
}

/// A tab of chat `0001`, called "A chat", and another tab after it, shown, so nothing marks the
/// chat seen: its pane.
fn unseen_chat(shell: &Entity<Shell>, cx: &mut TestAppContext) -> u64 {
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let thread = koyo_agent::ids::ThreadId("0001".into());
            let pane = Pane {
                title: "A chat".into(),
                ..Pane::of(Content::Chat(crate::model::ChatPane::of(thread, "claude")))
            };
            let id = pane.id;
            shared.workspace.push_tab(by, Tab::Single(pane));
            shared.workspace.push_tab(by, chat("another"));
            cx.notify();
            id
        })
    })
}

/// What goes on with a turn running or not, and something for the person or nothing.
fn going_on(turn: bool, attention: Option<Attention>) -> Activity {
    let work = Work {
        turn,
        ..Work::default()
    };
    Activity { work, attention }
}

#[gpui_kit::test]
fn a_tab_and_its_checkout_say_a_chat_works_and_that_it_wants_the_person(cx: &mut TestAppContext) {
    let (window, shell, roots) = sidebar_shell(&["sidebar-attention"], cx);
    unseen_chat(&shell, cx);
    draw(window, cx);
    let worktree = roots[0].clone();
    let hear = |status, needs, unread, cx: &mut TestAppContext| {
        hear(&shell, ("0001", &worktree), (status, needs, unread), cx);
    };
    let told = |cx: &TestAppContext| {
        cx.read(|cx| {
            let shell = shell.read(cx);
            let tab = &(shell.shared.read(cx).workspace)
                .branch(shell.win)
                .unwrap()
                .tabs()[0];
            let activity = shell.shared.read(cx).tab_activity(tab, cx);
            assert_eq!(
                shell.shared.read(cx).checkout_activity(&Seat::here(&worktree), cx),
                activity
            );
            activity
        })
    };
    hear(Status::Working, None, false, cx);
    assert_eq!(told(cx), going_on(true, None));
    hear(Status::Idle, None, true, cx);
    assert_eq!(told(cx), going_on(false, Some(Attention::Unread)));
    hear(Status::Working, None, true, cx);
    assert_eq!(told(cx), going_on(true, Some(Attention::Unread)), "both");
    hear(Status::Working, Some(RequestKind::Approval), false, cx);
    assert_eq!(told(cx), going_on(false, Some(Attention::NeedsYou)));
    hear(Status::Idle, None, false, cx);
    assert_eq!(told(cx), Activity::default(), "seen: nothing");
}

/// The selected checkout's tabs, by their first panes' titles.
fn listed(shell: &Entity<Shell>, cx: &TestAppContext) -> Vec<String> {
    cx.read(|cx| {
        let unit = (shell.read(cx).shared.read(cx).workspace)
            .branch(Win::Main)
            .expect("a checkout");
        let titles = unit.tabs().iter().map(|tab| tab.first().title.to_string());
        titles.collect()
    })
}

/// Takes up what `from` names by its middle and lets it go over the middle of what `to` names,
/// drawing at each step as a person's drag would be drawn.
fn drag(window: AnyWindowHandle, from: &'static str, to: &'static str, cx: &mut TestAppContext) {
    let (held, target) = (center_of(window, from, cx), center_of(window, to, cx));
    hold(window, held, cx);
    move_held(window, target, cx);
    draw(window, cx);
    let_go(window, target, cx);
}

/// Drags what `from` names off its list or grid and onto what `to` names, where that is once
/// what's in hand has left: a strip or a zone that takes it shows only then.
fn drag_onto(
    window: AnyWindowHandle,
    from: &'static str,
    to: &'static str,
    cx: &mut TestAppContext,
) {
    take_up(window, from, cx);
    let_go_on(window, to, cx);
}

#[gpui_kit::test]
fn a_space_slides_out_the_next_slides_in_and_both_come_to_rest(cx: &mut TestAppContext) {
    let (window, shell, roots) = sidebar_shell(&["sidebar-slide-app", "sidebar-slide-site"], cx);
    act(window, MoveProjectToNewSpace(Seat::here(&roots[1]).stand_in_key()), cx);
    assert_eq!(shown(&shell, cx).1, 1);
    cx.update(|cx| cx.set_reduce_motion(false));
    shell.update(cx, |shell, cx| shell.slide_to_space(0, cx));
    let offset = |cx: &TestAppContext| shell.read_with(cx, |shell, _| shell.swipe.glide.offset);
    let frame = std::time::Duration::from_millis(8);
    let mut seen = Vec::new();
    for _ in 0..240 {
        cx.executor().advance_clock(frame);
        (cx.update_window(window, |_, window, cx| window.simulate_next_frame(cx))).unwrap();
        draw(window, cx);
        seen.push((offset(cx), shown(&shell, cx).1));
    }
    assert!(
        seen.iter()
            .any(|&(offset, space)| space == 1 && offset > 1.)
    );
    assert!(
        seen.iter()
            .any(|&(offset, space)| space == 0 && offset < -1.)
    );
    assert_eq!(seen.last().copied(), Some((0., 0)));
    assert_eq!(shown(&shell, cx), (roots[0].clone(), 0));
}
