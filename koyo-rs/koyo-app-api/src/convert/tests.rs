//! The values whose message isn't theirs field for field, through the wire and back: a layout of
//! splits, a page's size and zoom, the branch prefix, a head, whose a page is, who drives
//! something, what a client did, a script's JSON, a setting left out or cleared, a list left
//! out, the tabs with and without the person's pages; what the wire can't carry or hold; and
//! refusals both ways.

use koyo_proto::app::v1 as pb;
use koyo_proto::workspace::v1 as ws;
use koyo_rpc::call::Invalid;
use serde_json::json;
use tonic::{Code, Status};

use super::{refusal, refused};
use crate::ops::activity::{ActivityDecision, ActivityEntry, ActivityError, ActivityKind, Caller};
use crate::ops::browser::{
    BrowserClickInput, BrowserEvalOutput, BrowserViewportInput, Consent, DeviceName, FitWord,
    Orientation, PageOwner, PagePlace, Viewport, ViewportMode, ViewportZoom,
};
use crate::ops::desktop::{DesktopClickInput, DesktopOpenInput, Modifier};
use crate::ops::device::DeviceTapInput;
use crate::ops::settings::{BranchPrefix, SettingsSetInput};
use crate::ops::shared::{Axis, Controller, Head, OpenKind, PaneSpec, PaneTree};
use crate::ops::tab::{TabListOutput, WorktreeTabs};
use crate::{CallError, ControlError, Details, ErrorCode, Look, Scope, TerminalColors};

/// A record or an answer through the wire and back.
fn round<D, P>(value: D) -> D
where
    D: Into<P> + TryFrom<P, Error = Invalid>,
{
    D::try_from(value.into()).unwrap()
}

/// An input through the wire and back.
fn asked<D, P>(value: D) -> D
where
    D: TryInto<P, Error = Invalid> + TryFrom<P, Error = Invalid>,
{
    D::try_from(value.try_into().unwrap()).unwrap()
}

fn viewport(mode: ViewportMode, device: Option<DeviceName>) -> Viewport {
    Viewport {
        mode,
        device,
        width: 393,
        height: 852,
        scale: 3.,
        mobile: true,
        touch: true,
        user_agent: None,
        orientation: Orientation::Portrait,
        zoom: ViewportZoom::Percent(75),
        shown_percent: 75,
        set_by: Some(Controller::Person),
    }
}

fn entry(kind: ActivityKind) -> ActivityEntry {
    ActivityEntry {
        at: 7,
        client: Caller::Chat("c-1".into()),
        kind,
        operation: None,
        summary: None,
        error: None,
        question: None,
        decision: None,
    }
}

#[test]
fn shapes_of_their_own_come_back_as_they_went() {
    let pane = |pane| Box::new(PaneTree::Pane { pane });
    let layout = PaneTree::Split {
        axis: Axis::Row,
        ratio: 0.3,
        first: pane(1),
        second: Box::new(PaneTree::Split {
            axis: Axis::Column,
            ratio: 0.5,
            first: pane(2),
            second: pane(3),
        }),
    };
    assert_eq!(round::<_, pb::PaneTree>(layout.clone()), layout);
    for zoom in [ViewportZoom::Fit(FitWord::Fit), ViewportZoom::Percent(75)] {
        assert_eq!(round::<_, pb::Zoom>(zoom), zoom);
    }
    let prefixes = [
        BranchPrefix::GithubUser,
        BranchPrefix::Custom("fs".into()),
        BranchPrefix::None,
    ];
    for prefix in prefixes {
        assert_eq!(round::<_, ws::Prefix>(prefix.clone()), prefix);
    }
    for head in [Head::Branch("main".into()), Head::Detached("4e1f".into())] {
        assert_eq!(round::<_, ws::Head>(head.clone()), head);
    }
    for who in [
        Controller::Agent("claude-code:7f".into()),
        Controller::Person,
    ] {
        assert_eq!(round::<_, pb::Controller>(who.clone()), who);
    }
    let sizes = [
        viewport(ViewportMode::Fill, None),
        viewport(ViewportMode::Responsive, None),
        viewport(ViewportMode::Device, Some(DeviceName::Pixel8)),
    ];
    for size in sizes {
        assert_eq!(round::<_, pb::Viewport>(size.clone()), size);
    }
    let mut call = entry(ActivityKind::Call);
    call.operation = Some("tab_open".into());
    call.error = Some(ActivityError {
        code: ErrorCode::ScopeDenied,
        message: "Not allowed.".into(),
    });
    let mut confirmed = entry(ActivityKind::Confirmation);
    confirmed.operation = Some("worktree_delete".into());
    confirmed.question = Some("Delete it?".into());
    confirmed.decision = Some(ActivityDecision::TimedOut);
    let mut allowed = entry(ActivityKind::Approval);
    allowed.decision = Some(ActivityDecision::Allowed);
    let mut on_a_phone = entry(ActivityKind::Call);
    on_a_phone.client = Caller::Device("00ff".into());
    for entry in [call, confirmed, allowed, on_a_phone] {
        assert_eq!(round::<_, pb::ActivityEntry>(entry.clone()), entry);
    }
    let look = Look {
        dark: TerminalColors {
            foreground: 0xffffff,
            background: 0x1a1a2e,
        },
        light: TerminalColors {
            foreground: 0x111111,
            background: 0xf4f0ff,
        },
    };
    assert_eq!(round::<_, pb::FollowLookResponse>(look), look);
}

#[test]
fn whose_a_page_is_comes_back_as_it_went() {
    let theirs = PageOwner {
        worktree: None,
        place: PagePlace::Pinned,
        persons: true,
        consent: Consent::Granted,
    };
    let ours = PageOwner {
        worktree: Some("/w".into()),
        place: PagePlace::Worktree,
        persons: false,
        consent: Consent::None,
    };
    for whose in [theirs, ours] {
        let page = crate::ops::browser::PageInfo {
            pane: 3,
            url: "https://example.com".into(),
            title: "Example".into(),
            loading: false,
            open: true,
            on_screen: true,
            whose,
            controller: None,
            viewport: viewport(ViewportMode::Fill, None),
            dialog: None,
        };
        assert_eq!(round::<_, pb::Page>(page.clone()), page);
    }
}

#[test]
fn a_scripts_json_comes_back_as_json_writes_it() {
    let value = json!({ "n": 1, "x": 1.5, "ok": true, "list": [null, "a"], "deep": { "k": -2 } });
    let output = BrowserEvalOutput { value };
    assert_eq!(
        round::<_, pb::EvaluateInPageResponse>(output.clone()),
        output
    );
}

#[test]
fn what_an_input_leaves_out_or_clears_stays_so() {
    for worktrees_dir in [None, Some(None), Some(Some("/w".to_owned()))] {
        let change = SettingsSetInput {
            worktrees_dir,
            ..SettingsSetInput::default()
        };
        assert_eq!(asked::<_, pb::SetSettingsRequest>(change.clone()), change);
    }
    let opened = DesktopOpenInput {
        app: "TextEdit".into(),
        file: None,
        args: Some(vec!["-a".into()]),
        persons_own: None,
        consent: None,
    };
    assert_eq!(
        asked::<_, pb::OpenDesktopAppRequest>(opened.clone()),
        opened
    );
    let bare = DesktopOpenInput {
        args: None,
        ..opened
    };
    assert_eq!(asked::<_, pb::OpenDesktopAppRequest>(bare.clone()), bare);
    let click = DesktopClickInput {
        element: Some("e4".into()),
        modifiers: Some(vec![Modifier::Cmd, Modifier::Shift]),
        ..DesktopClickInput::default()
    };
    assert_eq!(asked::<_, pb::ClickOnDesktopRequest>(click.clone()), click);
    let browser = PaneSpec {
        kind: OpenKind::Browser,
        url: Some("https://example.com".into()),
        file: None,
        line: None,
        column: None,
        terminal: None,
        name: None,
        command: None,
        chat: None,
        viewport: None,
    };
    assert_eq!(asked::<_, pb::NewPane>(browser.clone()), browser);
    let one = TabListOutput {
        worktrees: vec![WorktreeTabs {
            path: "/w".into(),
            tabs: Vec::new(),
        }],
        persons: None,
    };
    assert_eq!(round::<_, pb::Tabs>(one.clone()), one);
}

#[test]
fn what_the_wire_cant_carry_or_hold_is_invalid() {
    let unnamed = pb::PaneTree {
        node: Some(pb::pane_tree::Node::Split(Box::new(pb::Split {
            axis: 0,
            ..pb::Split::default()
        }))),
    };
    assert!(
        PaneTree::try_from(unnamed).is_err(),
        "a split names its axis"
    );
    let too_many = pb::TapDeviceRequest {
        at: Some(pb::Spot {
            at: Some(pb::spot::At::Element("e1".into())),
        }),
        fingers: 256,
        ..pb::TapDeviceRequest::default()
    };
    assert!(
        DeviceTapInput::try_from(too_many).is_err(),
        "fingers fit a byte"
    );
    let both = BrowserClickInput {
        element: Some("e2".into()),
        x: Some(1.),
        y: Some(2.),
        ..BrowserClickInput::default()
    };
    assert!(
        pb::ClickInPageRequest::try_from(both).is_err(),
        "a click is at one place"
    );
    let filled = BrowserViewportInput {
        fill: Some(true),
        zoom: Some(ViewportZoom::Percent(50)),
        ..BrowserViewportInput::default()
    };
    assert!(
        pb::SetPageViewportRequest::try_from(filled).is_err(),
        "filling takes nothing else"
    );
    let terminal = PaneSpec {
        kind: OpenKind::Terminal,
        url: Some("https://example.com".into()),
        file: None,
        line: None,
        column: None,
        terminal: None,
        name: None,
        command: None,
        chat: None,
        viewport: None,
    };
    assert!(
        pb::NewPane::try_from(terminal).is_err(),
        "a terminal has no address"
    );
}

#[test]
fn a_refusal_comes_back_with_its_code_its_advice_and_its_details() {
    let refusals = [
        ControlError::scope_denied(Scope::Destructive),
        ControlError::ambiguous("Which?", &["/a".to_owned(), "/b".to_owned()]),
        ControlError::chat_at_work(&["Chat one".to_owned()]),
        ControlError::invalid_input("No.").with_details(Details::Loss {
            changes: vec!["notes.txt".into()],
            unmerged: 2,
        }),
        ControlError::confirmation_pending(),
        ControlError::internal("Broke."),
    ];
    for error in refusals {
        let status = refusal(&error);
        assert_ne!(status.code(), Code::Ok);
        assert_eq!(refused(&status), CallError::Refused(error));
    }
    let scope = refusal(&ControlError::scope_denied(Scope::Read));
    assert_eq!(scope.code(), Code::PermissionDenied);
}

#[test]
fn a_bare_status_is_the_calls_end() {
    let behind = refused(&Status::unimplemented("no such method"));
    assert_eq!((behind.clone(), behind.code()), (CallError::OtherBuild, "unsupported"));
    let gone = refused(&Status::unavailable("connection closed"));
    assert_eq!((gone.code(), gone.retryable()), ("app_not_running", true));
    let late = refused(&Status::deadline_exceeded("too slow"));
    assert_eq!(late.refusal(), Some(ErrorCode::Timeout));
}

#[test]
fn a_refusal_of_the_gateway_between_is_the_app_out_of_reach_in_its_words() {
    let words = "No Mac with this chat open is connected to this server.";
    let failure = koyo_proto::pool::v1::Failure {
        code: koyo_proto::pool::v1::ErrorCode::ServiceDown.into(),
        retryable: true,
        details: None,
    };
    let status = koyo_rpc::detail::status(Code::Unavailable, words, &failure);
    assert_eq!(
        refused(&status),
        CallError::AppNotRunning {
            message: words.to_owned()
        }
    );
}
