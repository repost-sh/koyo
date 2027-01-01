//! The accounts' panel and their button as the app draws them, for accounts made up to show each
//! state: the one in use near the line with its five hours and a limit of Fable's alone, one at
//! the line with a limit of no model known yet, one read long ago whose week reset since, one with
//! its week alone, and a Google profile with its plan. Saved as PNGs in `.artifacts/qa/accounts/`,
//! dark and light. The panel is on a menu's fill and the button on a strip like the sidebar's
//! foot, on its card.
//!
//! ```sh
//! Q=$PWD/.artifacts/qa/accounts
//! KOYO_CONFIG_DIR=$Q/config KOYO_DATA_DIR=$Q/data KOYO_LOG_DIR=$Q/logs \
//!   TMPDIR=$PWD/.artifacts/q \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-accounts
//! ```

use std::process::ExitCode;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::{
    Action, AnyWindowHandle, AppContext as _, Context, Entity, IntoElement, ParentElement as _,
    Render, Styled as _, VisualTestAppContext, Window, div, hsla, px, size,
};

use super::model::{Bar, FIVE_HOURS, MODEL_LIMIT, Provider, Row, View, WEEKLY};
use super::panel::AccountsPanel;
use super::{Accounts, button};
use crate::menu::MenuBody as _;
use crate::menu::PADDING;
use crate::theme::{self, UseDarkTheme, UseLightTheme};
use crate::visual::{Result, out_dir};

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/accounts";
const DAY: f64 = 86_400.;

/// Draws the pictures and says where they are, or why it couldn't.
pub fn run() -> ExitCode {
    crate::visual::run(draw)
}

fn draw() -> Result<Vec<String>> {
    let out = out_dir(OUT)?;
    let platform = gpui_kit::platform::current_platform(false);
    let mut cx =
        VisualTestAppContext::with_asset_source(platform, Arc::new(gpui_kit::assets::AllAssets));
    cx.update(crate::test_support::init);
    let accounts = cx.update(|cx| super::accounts(cx));
    let now = super::now();
    let view = shown(now);
    accounts.update(&mut cx, |accounts, cx| {
        accounts.view = view.clone();
        cx.notify();
    });
    let window = cx
        .open_offscreen_window(size(px(380.), px(960.)), |window, cx| {
            let over = window.window_handle();
            let stage = cx.new(|cx| Stage::new(&accounts, view, over, cx));
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .map_err(|error| error.to_string())?;
    let mut said = Vec::new();
    let themes: [(&dyn Action, &str); 2] = [(&UseDarkTheme, "dark"), (&UseLightTheme, "light")];
    for (theme, shade) in themes {
        cx.update(|cx| cx.dispatch_action(theme));
        cx.run_until_parked();
        (cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx)))
            .map_err(|error| error.to_string())?;
        let image = (cx.capture_screenshot(window.into())).map_err(|error| error.to_string())?;
        let path = out.join(format!("accounts-{shade}.png"));
        image.save(&path).map_err(|error| error.to_string())?;
        said.push(format!("saved {}", path.display()));
    }
    Ok(said)
}

/// The panel over a strip like the sidebar's foot, holding the button.
struct Stage {
    accounts: Entity<Accounts>,
    panel: Entity<AccountsPanel>,
}

impl Stage {
    fn new(
        accounts: &Entity<Accounts>,
        view: View,
        over: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) -> Stage {
        let panel = cx.new(|cx| AccountsPanel::new(accounts, view, over, cx));
        Stage {
            accounts: accounts.clone(),
            panel,
        }
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let view = self.accounts.read(cx).view.clone();
        let extent = self.panel.read(cx).extent(window, cx);
        let dark = p.text.l > 0.5;
        let backdrop = if dark {
            hsla(0.08, 0.2, 0.16, 1.)
        } else {
            hsla(0.1, 0.3, 0.86, 1.)
        };
        let foot = div()
            .w(px(260.))
            .h(px(34.))
            .px(px(6.))
            .flex()
            .items_center()
            .rounded(px(10.))
            .bg(p.card)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .child(button::drawn(&view, cx)),
            )
            .child(
                div().flex_shrink_0().flex().justify_center().child(
                    div()
                        .w(px(18.))
                        .h(px(6.))
                        .rounded_full()
                        .bg(p.text.opacity(0.9)),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_end()
                    .child(div().w(px(24.)).flex().justify_center().text_color(p.muted).child("+")),
            );
        div()
            .size_full()
            .bg(backdrop)
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .w(extent.width + px(2. * PADDING))
                    .h(extent.height + px(2. * PADDING))
                    .p(px(PADDING))
                    .rounded(px(12.))
                    .bg(p.card)
                    .child(self.panel.clone()),
            )
            .child(foot)
    }
}

fn window(label: &str, percent: f64, resets_in: f64, now: f64) -> Bar {
    Bar {
        label: label.to_owned().into(),
        percent: Some(percent),
        resets_at: Some(now + resets_in),
        rolls_every: None,
    }
}

fn account(email: &str, bars: Vec<Bar>, read_ago: f64, now: f64) -> Row {
    Row {
        number: email.to_owned(),
        provider: Provider::Anthropic,
        email: email.to_owned().into(),
        plan: None,
        in_use: false,
        bars,
        measured_at: Some(now - read_ago),
        key: None,
        expires_at: Some(now + 300. * DAY),
    }
}

/// Four Claude accounts, the first in use, and a Google profile.
fn shown(now: f64) -> View {
    let reset = 3. * DAY + 11. * 3600.;
    let mut in_use = account(
        "ana@example.com",
        vec![
            window(WEEKLY, 81., reset, now),
            window(FIVE_HOURS, 34., 2. * 3600., now),
            window("Fable 5.2", 69., reset, now),
        ],
        60.,
        now,
    );
    in_use.in_use = true;
    let at_line = account(
        "bob@acme.dev",
        vec![
            window(WEEKLY, 93., DAY + 2. * 3600., now),
            window(MODEL_LIMIT, 40., DAY + 2. * 3600., now),
        ],
        240.,
        now,
    );
    let reset_since = account(
        "carl@example.com",
        vec![window(WEEKLY, 64., -2. * 3600., now)],
        6. * DAY,
        now,
    );
    let week_alone = account(
        "dee@example.com",
        vec![window(WEEKLY, 12., 4. * DAY, now)],
        15. * 60.,
        now,
    );
    let profile = vec![
        window(WEEKLY, 18., 5. * DAY, now),
        window(FIVE_HOURS, 42., 3. * 3600., now),
    ];
    let google = Row {
        number: "google-default".to_owned(),
        provider: Provider::Google,
        plan: Some("Google AI Pro".into()),
        in_use: true,
        expires_at: None,
        ..account("dev@gmail.com", profile, 120., now)
    };
    let grok = Row {
        number: "default".to_owned(),
        provider: Provider::Grok,
        plan: Some("SuperGrok Heavy".into()),
        in_use: true,
        expires_at: None,
        ..account(
            "dev@example.com",
            vec![window(WEEKLY, 9., 4. * DAY + 13. * 3600., now)],
            45.,
            now,
        )
    };
    View {
        rows: vec![in_use, at_line, reset_since, week_alone, google, grok],
    }
}
