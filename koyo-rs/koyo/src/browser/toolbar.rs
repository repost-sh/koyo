//! The toolbar in a page's pane header: history, reload, the address, responsive mode and the
//! inspector; none while the address bar is in the sidebar, which has them with the window's top
//! row (`docs/layout.md`). And what's shown over the page itself: the start page, a notice when the
//! engine or the page failed, and the bar that says who has the page when it's contested, over
//! what keeps the person's pointer from a page an agent holds.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, Bounds, ClickEvent, Context, Div, ElementId, Empty, Focusable as _,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, deferred, div, px, relative,
};
use koyo_browser_ipc::{AppRequest, Go, Hung};

use super::control::Leased as _;
use super::host::HostStatus;
use super::view::{BrowserView, Notice};
use crate::theme::held::{self, Held, Said};
use crate::responsive::bar::toggle_button;
use crate::checklist::{Line, Mark};
use crate::settings;
use crate::shell::checklist::{self, Scale};
use crate::shell::{address_bar_menu, icon, icon_button};
use crate::theme::{self, Palette};

/// Back, or forward: a click goes a step; held, or pressed with the right button, it lists
/// the pages that way.
fn history_button(back: bool, enabled: bool, cx: &mut Context<BrowserView>) -> Div {
    let (id, glyph, name, to) = if back {
        ("browser-back", IconName::ArrowLeft, "Back", Go::Back)
    } else {
        (
            "browser-forward",
            IconName::ArrowRight,
            "Forward",
            Go::Forward,
        )
    };
    let button = icon_button(id, glyph, name, cx)
        .small()
        .disabled(!enabled)
        .on_click(cx.listener(move |this, _, _, cx| {
            if !this.ends_history_hold() {
                this.go(to, cx);
            }
        }));
    super::history::button(button, back, enabled, cx)
}

/// The icons of the extensions pinned to the toolbar (`docs/extensions.md` 5), right of the
/// address: a press runs one's action, a right press opens its menu.
fn pinned_extensions(view: &BrowserView, p: Palette, cx: &mut Context<BrowserView>) -> Vec<AnyElement> {
    use gpui_kit::component::tooltip::Tooltip;

    use super::extensions::icon;
    if !view.browses() {
        return Vec::new();
    }
    let shown = view.extensions(true, cx);
    let buttons = shown.into_iter().enumerate().map(|(index, shown)| {
        let says = shown.title.clone();
        let (pressed, asked, held) = (shown.id.clone(), shown.clone(), shown.id.clone());
        let drawn = Rc::new(Cell::new(Bounds::default()));
        let measured = drawn.clone();
        crate::button::bare(("browser-extension", index))
            .debug_selector(move || format!("browser-extension-{index}"))
            .size(px(28.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(move |button| button.bg(p.hover))
            .tooltip(move |window, cx| Tooltip::new(says.clone()).build(window, cx))
            .child(icon::face(&shown, p.text, p.selected).on_prepaint(move |bounds, _, _| measured.set(bounds)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    this.extension_pointer_down(&held, cx);
                }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.extension_act(&pressed, drawn.get(), window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.extension_menu(&asked, event.position, window, cx);
                }),
            )
            .into_any_element()
    });
    buttons.collect()
}

impl BrowserView {
    /// The toolbar, as the pane's header shows it.
    pub fn header(&self) -> AnyView {
        self.header.clone().into()
    }

    pub(super) fn gone(&mut self, reason: String, cx: &mut Context<Self>) {
        self.notice = Some(Notice::Gone(reason));
        cx.notify();
    }

    pub(super) fn failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.notice = Some(Notice::Failed(message));
        cx.notify();
    }

    pub(super) fn unresponsive(&mut self, cx: &mut Context<Self>) {
        self.notice = Some(Notice::Unresponsive { stopping: false });
        cx.notify();
    }

    pub(super) fn responsive(&mut self, cx: &mut Context<Self>) {
        if matches!(self.notice, Some(Notice::Unresponsive { .. })) {
            self.notice = None;
            cx.notify();
        }
    }

    /// The person waits for the page that stopped answering, whose notice goes, or stops it,
    /// whose notice says so until the page says its renderer went.
    pub(super) fn hung(&mut self, choice: Hung, cx: &mut Context<Self>) {
        let asking = matches!(self.notice, Some(Notice::Unresponsive { stopping: false }));
        if !asking || !self.person_uses(cx) {
            return;
        }
        let pane = self.pane;
        self.send_to_page(AppRequest::Hung { pane, choice }, cx);
        self.notice = match choice {
            Hung::Wait => None,
            Hung::Stop => Some(Notice::Unresponsive { stopping: true }),
        };
        cx.notify();
    }
}

/// The toolbar, in the pane's header: history, reload, the address and the inspector, lit while
/// the shell shows the `DevTools`. None while the address bar is in the sidebar, the page fills
/// the screen, or the pane isn't a page the person browses: `DevTools` of their own, or the
/// Editor's workbench.
pub(super) fn toolbar(
    view: &mut BrowserView,
    window: &mut Window,
    cx: &mut Context<BrowserView>,
) -> AnyElement {
    if settings::get(cx).address_in_sidebar() || view.fills_screen() || !view.browses() {
        return Empty.into_any_element();
    }
    let p = theme::palette(cx);
    let page = &view.page;
    let (open, controls) = (view.is_open(cx), view.controls(cx));
    let editing = view.address.read(cx).focus_handle(cx).is_focused(window);
    let (loading, inspecting) = (controls.loading, view.devtools.is_some());
    div()
        .relative()
        .size_full()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(2.))
        .children(progress(page.loading, view.progress, p))
        .child(history_button(true, controls.back, cx))
        .child(history_button(false, controls.forward, cx))
        .child(
            icon_button(
                "browser-reload",
                if loading {
                    IconName::X
                } else {
                    IconName::RefreshCw
                },
                if loading { "Stop" } else { "Reload" },
                cx,
            )
            .small()
            .disabled(!controls.reload)
            .on_click(cx.listener(|this, _, _, cx| this.reload_or_stop(cx))),
        )
        .child(address(view, editing, window, cx))
        .children(view.zoom_chip(cx))
        .children(pinned_extensions(view, p, cx))
        .child(
            toggle_button(
                "browser-responsive",
                view.responsive.mode.is_some(),
                &super::ToggleResponsive,
                "BrowserPage",
                cx,
            )
            .disabled(view.is_start_page())
            .on_click(cx.listener(|this, _, _, cx| this.toggle_responsive(cx))),
        )
        .child(
            icon_button(
                "browser-inspect",
                IconName::Inspector,
                if inspecting {
                    "Hide DevTools"
                } else {
                    "Show DevTools"
                },
                cx,
            )
            .small()
            .selected(inspecting)
            .disabled(!(open || inspecting))
            .on_click(cx.listener(|this, _, _, cx| this.inspect(None, cx))),
        )
        .into_any_element()
}

/// A line over the header's foot while the page loads, as long as the share loaded.
fn progress(loading: bool, percent: u8, p: Palette) -> Option<Div> {
    loading.then(|| {
        let share = f32::from(percent.max(8)) / 100.;
        div()
            .debug_selector(|| "browser-progress".to_owned())
            .absolute()
            .left_0()
            .bottom(px(-1.))
            .h(px(2.))
            .w(relative(share))
            .bg(p.accent)
    })
}

/// The address field, with a lock while a secure page shows in it. Right-clicked while it isn't
/// being typed in, it opens the address bar's menu (`shell::address_bar_menu`), the field not
/// taking the keyboard for it; being typed in, its text's own menu.
fn address(
    view: &BrowserView,
    editing: bool,
    window: &mut Window,
    cx: &mut Context<BrowserView>,
) -> impl IntoElement + use<> {
    let p = theme::palette(cx);
    let secure = view.page.url.starts_with("https://");
    let id = ElementId::NamedInteger("browser-address".into(), view.pane);
    let (hovered, hover) = theme::hover::eased(id.clone(), super::site::FADE, window, cx);
    let shown = super::site::shown(view, hovered, cx);
    let ends = (!editing).then(|| super::site::buttons(view, &cx.entity(), p.muted, shown, Vec::new(), cx)).flatten();
    div()
        .id(id)
        .debug_selector(|| "browser-address".to_owned())
        .on_hover(hover)
        .when(!editing, |field| {
            field.capture_any_mouse_down(|event, window, cx| {
                if event.button == MouseButton::Right {
                    cx.stop_propagation();
                    address_bar_menu(cx).show(event.position, window, cx);
                }
            })
        })
        .key_context("BrowserAddress")
        .relative()
        .children(crate::marks::mark("browser-address"))
        .ml_1()
        .h(px(26.))
        .min_w_0()
        .flex_1()
        .flex()
        .items_center()
        .gap(px(6.))
        .px_2()
        .rounded(px(8.))
        .bg(p.raised)
        .border_1()
        .border_color(if editing { p.accent } else { p.hairline })
        .when(secure && !editing, |field| {
            field.child(icon(IconName::Lock, 12.).text_color(p.muted))
        })
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(Input::new(&view.address).appearance(false).small()),
        )
        .children(ends)
}

/// The pill at the bottom of the page while it's contested: an agent using it, with the
/// person's way to take it; or the person having taken it from an agent, with the way to give
/// it back.
pub(super) fn control_bar(view: &BrowserView, cx: &mut Context<BrowserView>) -> Option<AnyElement> {
    let said = view.lease.control.said()?;
    let held = if matches!(said, Said::Watching) {
        let take = cx.listener(|this, _: &ClickEvent, _, cx| this.take_control(cx));
        Held { said, id: "browser-take-control", on_click: Box::new(take) }
    } else {
        let give_back = cx.listener(|this, _: &ClickEvent, _, cx| this.give_back(cx));
        Held { said, id: "browser-give-back", on_click: Box::new(give_back) }
    };
    Some(held::bar(held))
}

/// What lies over the page while an agent holds it, under the pill: it takes the pointer,
/// presses, hovers and the wheel alike, so nothing the person does reaches the page until they
/// take control.
pub(super) fn watched(view: &BrowserView) -> Option<AnyElement> {
    view.agent_holding()?;
    let glass = div().id("browser-watched").absolute().inset_0().occlude();
    Some(deferred(glass).into_any_element())
}

/// What a notice's button does.
pub(super) type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A notice's button: its id, what it says, and what it does.
pub(super) type Action = (&'static str, &'static str, OnClick);

/// What's said where a page can't be shown, with a row of buttons under it when there's
/// something to do about it.
pub(super) fn notice(p: Palette, message: &Line, actions: Vec<Action>) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .child(
            div()
                .max_w(px(420.))
                .text_center()
                .text_color(p.muted)
                .child(checklist::waited(message, Scale::Text, p)),
        )
        .when(!actions.is_empty(), |notice| {
            notice.child(div().flex().gap_2().children(actions.into_iter().map(
                |(id, label, on_click)| {
                    held::button(id, label, (p.raised, p.hover))
                        .text_sm()
                        .text_color(p.text)
                        .on_click(on_click)
                },
            )))
        })
}

/// What covers the page when it can't be shown: the engine failed or is starting, or the
/// page stopped.
pub(super) fn overlay(
    view: &BrowserView,
    status: &HostStatus,
    cx: &mut Context<BrowserView>,
) -> Option<AnyElement> {
    let start = view.is_start_page();
    let p = theme::palette(cx);
    let (message, actions): (Line, Vec<Action>) = match (&view.notice, status) {
        (_, HostStatus::Failed(message)) if !start => (Line::said(message.clone()), Vec::new()),
        (Some(Notice::Gone(reason)), _) => {
            let reload = cx.listener(|this, _: &ClickEvent, _, cx| this.go(Go::Reload, cx));
            (
                Line::said(reason.clone()),
                vec![("browser-notice-reload", "Reload", Box::new(reload))],
            )
        }
        (Some(Notice::Unresponsive { stopping: true }), _) => (
            Line::marked(Mark::Working, "Stopping this page"),
            Vec::new(),
        ),
        (Some(Notice::Unresponsive { stopping: false }), _) => {
            let wait = cx.listener(|this, _: &ClickEvent, _, cx| this.hung(Hung::Wait, cx));
            let stop = cx.listener(|this, _: &ClickEvent, _, cx| this.hung(Hung::Stop, cx));
            (
                Line::said("This page isn't responding. You can wait for it, or stop it."),
                vec![
                    ("browser-notice-wait", "Wait", Box::new(wait)),
                    ("browser-notice-stop", "Stop page", Box::new(stop)),
                ],
            )
        }
        (Some(Notice::Failed(message)), _) => (Line::said(message.clone()), Vec::new()),
        (None, HostStatus::Starting) if !start && view.starting_long(cx) => (
            Line::marked(Mark::Working, "Starting the browser"),
            Vec::new(),
        ),
        _ => return None,
    };
    Some(
        notice(p, &message, actions)
            .absolute()
            .inset_0()
            .bg(p.floating())
            .occlude()
            .into_any_element(),
    )
}

/// What a new tab shows until an address is entered.
pub(super) fn start_page(p: Palette) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .child(icon(IconName::Globe, 28.).text_color(p.muted))
        .child(
            div()
                .text_sm()
                .text_color(p.muted)
                .child("Type an address or a search above"),
        )
}

/// What the strip calls a page: its title, else its address.
pub fn tab_title(title: &str, url: &str) -> String {
    if !title.is_empty() {
        title.to_owned()
    } else if url.is_empty() {
        crate::model::PaneKind::Browser.new_tab_title().into()
    } else {
        display_url(url)
    }
}

/// An address as the strip shows it: no scheme, no trailing slash.
pub fn display_url(url: &str) -> String {
    let rest = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .trim_start_matches("www.");
    rest.strip_suffix('/').unwrap_or(rest).to_owned()
}

#[cfg(test)]
mod tests;
