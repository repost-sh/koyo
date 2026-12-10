//! The accounts by provider, each group under its mark, and the panel's window fitting what's
//! drawn as accounts come and go: the panel on made-up views, with no pool to change them.

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, TestAppContext, VisualTestContext, px, size,
};
use super::on;
use crate::accounts::Accounts;
use crate::accounts::model::{Bar, Group, Provider, Row, View, WEEKLY};
use crate::accounts::panel::{AccountsPanel, WIDTH};
use crate::menu::MenuBody as _;
use crate::test_support::in_window;

fn row(provider: Provider, email: &str) -> Row {
    Row {
        number: email.to_owned(),
        provider,
        email: email.to_owned().into(),
        plan: None,
        in_use: false,
        bars: Vec::new(),
        measured_at: None,
        key: None,
        expires_at: None,
    }
}

#[test]
fn each_providers_accounts_are_a_group_in_the_order_its_first_comes() {
    let ana = row(Provider::Anthropic, "ana@example.com");
    let bob = row(Provider::Anthropic, "bob@example.com");
    let dev = row(Provider::Google, "dev@gmail.com");
    let view = View {
        rows: vec![ana.clone(), bob.clone(), dev.clone()],
    };
    let claude = Group {
        provider: Provider::Anthropic,
        rows: vec![&ana, &bob],
    };
    let google = Group {
        provider: Provider::Google,
        rows: vec![&dev],
    };
    assert_eq!(view.groups(), [claude, google]);
    assert!(View::default().groups().is_empty());
}

/// The panel on made-up accounts, in a window as wide as it is.
struct Shown {
    accounts: Entity<Accounts>,
    window: AnyWindowHandle,
    panel: Entity<AccountsPanel>,
}

impl Shown {
    /// With no pool, so only what's shown changes the accounts.
    fn new(cx: &mut TestAppContext) -> Shown {
        let accounts = on(cx);
        let (window, panel) = in_window(size(px(WIDTH), px(900.)), cx, |window, cx| {
            let over = window.window_handle();
            cx.new(|cx| AccountsPanel::new(&accounts, View::default(), over, cx))
        });
        Shown {
            accounts,
            window,
            panel,
        }
    }

    /// Shows `view` and checks the panel is drawn as tall as it says it is, which its window
    /// is sized by.
    fn fits(&self, view: View, cx: &mut TestAppContext) -> VisualTestContext {
        self.accounts.update(cx, |accounts, cx| {
            accounts.view = view;
            cx.notify();
        });
        let mut drawn = VisualTestContext::from_window(self.window, cx);
        drawn.run_until_parked();
        let end = (drawn.debug_bounds("accounts-panel-end")).expect("the panel is drawn");
        let extent = drawn.update(|window, cx| self.panel.read(cx).extent(window, cx));
        assert!(
            (end.top() - extent.height).abs() < px(0.5),
            "drawn {:?} tall, sized {:?}",
            end.top(),
            extent.height
        );
        drawn
    }
}

#[gpui_kit::test]
fn the_mark_heads_claudes_accounts_and_the_window_fits_as_they_change(cx: &mut TestAppContext) {
    let shown = Shown::new(cx);
    let mark = |drawn: &mut VisualTestContext| drawn.debug_bounds("accounts-mark-Anthropic");
    let one = View {
        rows: vec![row(Provider::Anthropic, "ana@example.com")],
    };
    let drawn = &mut shown.fits(one, cx);
    let above = mark(drawn).expect("the mark is drawn");
    let ana = (drawn.debug_bounds("accounts-row-ana@example.com")).expect("ana is drawn");
    assert!(above.bottom() <= ana.top(), "{above:?} over {ana:?}");
    assert!(above.size.height > px(0.), "{above:?}");
    let over = above.top() + px(crate::menu::PADDING);
    let (block, letters) = (
        ana.top() - above.bottom(),
        ana.top() + px(12.) - above.bottom(),
    );
    assert!(
        (over - letters).abs() < px(0.5),
        "{over:?} over it, {letters:?} under it"
    );
    assert!(block >= px(4.), "{block:?} to ana's block");
    let mut bob = row(Provider::Anthropic, "bob@example.com");
    bob.bars = vec![Bar {
        label: WEEKLY.into(),
        percent: Some(93.),
        resets_at: None,
        pace: None,
        rolls_every: None,
    }];
    let more = View {
        rows: vec![row(Provider::Anthropic, "ana@example.com"), bob],
    };
    shown.fits(more, cx);
    let drawn = &mut shown.fits(View::default(), cx);
    assert_eq!(mark(drawn), None);
}
