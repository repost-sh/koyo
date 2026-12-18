//! The launcher's state: the kind picked, what's typed and the host completing it in the field,
//! the rows for them and the row picked, and the search engine's suggestions as they come. Text
//! dismissed is offered again for a while (`dismissed`). Opened on a page (⌘L), the field starts
//! with the page's address, and a page or a search picked loads in that page.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, Focusable as _, Subscription,
    Task, WeakEntity, Window,
};

use super::Kind;
use super::here::Here;
use super::rows::{self, Act, Query, Row};
use crate::history;
use crate::list::stepped;
use crate::modal;
use crate::shell::Shell;

/// How wide the launcher is.
pub const WIDTH: f32 = 680.;
/// How high its field is, a kind's tile with the room under it, a row, and the room round the
/// rows.
pub const FIELD: f32 = 56.;
pub const TILE: f32 = 60.;
const TILES: f32 = TILE + 12.;
pub const ROW: f32 = 38.;
pub const LIST_PADDING: f32 = 6.;
/// Where the launcher is: floating over the window, or in a pane of it, by its id, a new tab not
/// yet anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    Floating,
    Pane(u64),
}

/// The page the launcher opened on (⌘L): what's typed loads in it rather than in a new tab.
pub struct Page {
    /// Its pane.
    pub pane: u64,
    /// Its address as the launcher opened, which the field starts with.
    pub address: String,
}

/// Opens the launcher over `window`, which `shell` shows, for a tab on the checkout `here` says,
/// or on `page`, whose address it starts with. The kind it opened on.
pub fn open(
    shell: WeakEntity<Shell>,
    here: Here,
    page: Option<Page>,
    window: &mut Window,
    cx: &mut App,
) -> Kind {
    let behind = window.window_handle();
    let (text, kind) = match &page {
        Some(page) => (page.address.clone(), Kind::Browser),
        None => super::dismissed::take(cx),
    };
    let kind = if here.offers_kinds() { kind } else { Kind::Browser };
    let rows = first_rows(kind, &text, &here, cx);
    modal::open_floating(WIDTH, height(rows.len(), here.offers_kinds()), window, cx, |window, cx| {
        Launcher::new(
            (shell, behind),
            here,
            (page, Seat::Floating),
            (text, kind),
            rows,
            window,
            cx,
        )
    });
    kind
}

/// The launcher of pane `pane` of `window`, which `shell` shows, for a tab on the checkout `here`
/// says: what's picked in it takes the pane's place.
pub fn in_pane(
    (shell, pane): (WeakEntity<Shell>, u64),
    here: Here,
    window: &mut Window,
    cx: &mut Context<Launcher>,
) -> Launcher {
    let behind = window.window_handle();
    let (text, kind) = super::dismissed::take(cx);
    let rows = first_rows(kind, &text, &here, cx);
    let shown = (shell, behind);
    Launcher::new(shown, here, (None, Seat::Pane(pane)), (text, kind), rows, window, cx)
}

/// The rows a launcher opens with, `text` typed in it for a tab of `kind`.
fn first_rows(kind: Kind, text: &str, here: &Here, cx: &mut App) -> Vec<Row> {
    let query = Query {
        kind,
        typed: text,
        autofilled: None,
        here,
        suggested: &[],
    };
    rows::rows(&query, cx)
}

/// How high the floating launcher is with `rows` rows, and the kinds' tiles if it has them.
pub fn height(rows: usize, tiles: bool) -> f32 {
    let tiles = if tiles { TILES } else { 0. };
    let rows = if rows == 0 {
        0.
    } else {
        1. + 2. * LIST_PADDING + rows as f32 * ROW
    };
    FIELD + tiles + rows
}

pub struct Launcher {
    pub(super) input: Entity<InputState>,
    pub(super) kind: Kind,
    pub(super) rows: Vec<Row>,
    /// The row Enter picks: none with nothing typed, so Enter opens an empty tab.
    pub(super) selected: Option<usize>,
    /// What the person typed, a completion aside.
    typed: String,
    /// The host completing what's typed, selected in the field after it, and the hosts that may,
    /// worked out once something's typed.
    autofilled: Option<String>,
    origins: Option<history::Origins>,
    pub(super) here: Here,
    /// The page it opened on, if it did.
    page: Option<Page>,
    pub(super) seat: Seat,
    /// The search engine's suggestions for what's typed, and the fetch on its way.
    suggested: Vec<String>,
    suggesting: Option<Task<()>>,
    pub(super) shell: WeakEntity<Shell>,
    /// The window the launcher sits over, where tabs open.
    behind: AnyWindowHandle,
    /// Whether a row was picked, so what's typed isn't kept as dismissed.
    picked: bool,
    /// The height the window was last made, so it's only asked to change when the rows do.
    pub(super) fitted: f32,
    _subscriptions: Vec<Subscription>,
}

impl Launcher {
    /// The launcher over the window `behind`, which `shell` shows, on the checkout `here`
    /// says and on `page` if it opened on one, starting with `text` for a tab of `kind`.
    fn new(
        (shell, behind): (WeakEntity<Shell>, AnyWindowHandle),
        here: Here,
        (page, seat): (Option<Page>, Seat),
        (text, kind): (String, Kind),
        rows: Vec<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(kind.placeholder()));
        if !text.is_empty() {
            input.update(cx, |input, cx| {
                input.set_value(text.clone(), window, cx);
                input.select_all(window, cx);
            });
        }
        input.focus_handle(cx).focus(window, cx);
        let _subscriptions = vec![
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                InputEvent::Change => this.typed_changed(window, cx),
                InputEvent::PressEnter { .. } => this.pick(this.selected, window, cx),
                _ => {}
            }),
            cx.observe(&crate::devices::devices(cx), |this: &mut Self, _, cx| {
                if this.kind == Kind::Device {
                    this.refresh(cx);
                }
            }),
            history::observe_icons(cx, |_: &mut Self, cx| cx.notify()),
            cx.on_release(|this, cx| {
                let untouched = (this.page.as_ref()).is_some_and(|page| page.address == this.typed);
                let dismissed = this.seat == Seat::Floating && !this.picked && !untouched;
                if dismissed {
                    super::dismissed::keep(&this.typed, this.kind, cx);
                }
            }),
        ];
        let selected = (!text.trim().is_empty() && !rows.is_empty()).then_some(0);
        let mut launcher = Launcher {
            input,
            kind,
            fitted: height(rows.len(), here.offers_kinds()),
            rows,
            selected,
            typed: text,
            autofilled: None,
            origins: None,
            here,
            page,
            seat,
            suggested: Vec::new(),
            suggesting: None,
            shell,
            behind,
            picked: false,
            _subscriptions,
        };
        launcher.suggest(cx);
        launcher.list_devices(cx);
        launcher
    }

    /// Asks for Koyo's simulators again when the kind is Device: they change outside Koyo too.
    fn list_devices(&self, cx: &mut Context<Self>) {
        if self.kind == Kind::Device {
            crate::devices::devices(cx).update(cx, crate::devices::Devices::refresh);
        }
    }

    /// Reaches the agent host when the kind turns to Chat, as a first chat tab does: until it's
    /// reached it hasn't said which agents are ready, and the new chat has nowhere to open but
    /// where the settings say. The shell reaches it for a launcher that opens on Chat
    /// (`Shell::open_launcher_on`).
    fn reach_chats(&self, cx: &mut Context<Self>) {
        if self.kind != Kind::Chat {
            return;
        }
        let host = self.here.host;
        (self.shell)
            .update(cx, |shell, cx| {
                shell.shared.update(cx, |shared, cx| shared.reach_chats(&host, cx));
            })
            .ok();
    }

    /// What's typed changed: a host completes it if it grew at its end, as Firefox autofills, and
    /// the rows and suggestions follow.
    fn typed_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (value, cursor) = {
            let input = self.input.read(cx);
            (input.value().to_string(), input.cursor())
        };
        let grew = value.len() > self.typed.len() && value.starts_with(&self.typed);
        self.typed = value;
        self.autofilled = None;
        if self.kind == Kind::Browser && grew && cursor == self.typed.len() {
            self.autofill(window, cx);
        }
        self.requery(cx);
    }

    /// Completes what's typed with the host the history offers, the completion selected so typing
    /// on replaces it.
    fn autofill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.typed.is_ascii() {
            return;
        }
        let origins =
            (self.origins).get_or_insert_with(|| history::get(cx).origins(history::now()));
        let typed = &self.typed;
        let host = origins.complete(typed);
        let Some(rest) = host
            .as_ref()
            .and_then(|host| host.get(typed.len()..))
            .filter(|rest| !rest.is_empty())
        else {
            return;
        };
        let filled = format!("{typed}{rest}");
        let at = typed.len()..filled.len();
        self.input.update(cx, |input, cx| {
            input.set_value(filled, window, cx);
            input.set_selected_range(at, cx);
        });
        self.autofilled = host;
    }

    /// The rows and the search engine's suggestions follow what's typed, or the kind.
    fn requery(&mut self, cx: &mut Context<Self>) {
        self.refresh(cx);
        self.suggest(cx);
    }

    /// Where it is, taken again, and its rows for it: a launcher pane's tab shown anew, with tabs
    /// opened and closed and pages visited since it was made.
    pub(super) fn take_here(&mut self, here: Here, cx: &mut Context<Self>) {
        self.here = here;
        self.refresh(cx);
    }

    /// Makes the rows for what's typed: the first picked once something is, none with nothing.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = Query {
            kind: self.kind,
            typed: &self.typed,
            autofilled: self.autofilled.as_deref(),
            here: &self.here,
            suggested: &self.suggested,
        };
        self.rows = rows::rows(&query, cx);
        self.selected = (!self.typed.trim().is_empty() && !self.rows.is_empty()).then_some(0);
        cx.notify();
    }

    /// Asks the search engine what it suggests for what's typed, in a browser, once typing pauses
    /// and if the person lets it; suggestions that no longer fit what's typed go meanwhile.
    fn suggest(&mut self, cx: &mut Context<Self>) {
        let typed = self.typed.trim().to_owned();
        let lower = typed.to_lowercase();
        self.suggested
            .retain(|suggested| suggested.to_lowercase().starts_with(&lower));
        self.suggesting = None;
        if self.kind != Kind::Browser || !super::suggest::wanted(&typed, cx) {
            self.suggested.clear();
            return;
        }
        let fetched = super::suggest::fetch(typed.clone(), cx);
        self.suggesting = Some(cx.spawn(async move |this, cx| {
            let Some(suggested) = fetched.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.typed.trim() == typed {
                    this.suggested = suggested;
                    let selected = this.selected;
                    this.refresh(cx);
                    this.selected = selected
                        .filter(|at| *at < this.rows.len())
                        .or(this.selected);
                }
            })
            .ok();
        }));
    }

    /// Goes to the kind `by` steps on, what's typed kept, a completion let go. Where only a page
    /// opens there's no other kind, and nothing changes.
    pub(super) fn step_kind(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_kind(self.kind.step(by), window, cx);
    }

    /// Goes to `kind`, as Tab does to the one after.
    pub(super) fn choose_kind(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        if !self.here.offers_kinds() {
            return;
        }
        self.kind = kind;
        let typed = self.typed.clone();
        let completed = self.autofilled.take().is_some();
        self.input.update(cx, |input, cx| {
            input.set_placeholder(kind.placeholder(), window, cx);
            if completed {
                input.set_value(typed, window, cx);
            }
        });
        self.list_devices(cx);
        self.reach_chats(cx);
        self.requery(cx);
    }

    /// A kind's tile clicked: goes to `kind`, and with nothing typed opens it, as Enter would.
    pub(super) fn open_kind(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_kind(kind, window, cx);
        if self.typed.trim().is_empty() {
            self.pick(None, window, cx);
        }
    }

    /// Moves the pick `by` rows, from none to the first going down or the last going up.
    pub(super) fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        self.selected = stepped(self.selected, by, self.rows.len());
        cx.notify();
    }

    /// → takes the completion in the field, or the picked row's text into it, at the field's end,
    /// and with neither to take goes to the place after the one the new chat opens in; elsewhere
    /// it moves the caret.
    pub(super) fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (value, cursor, selection) = {
            let input = self.input.read(cx);
            (
                input.value().to_string(),
                input.cursor(),
                input.selected_range(),
            )
        };
        let text = if self.autofilled.is_some() && selection.end == value.len() {
            value
        } else {
            let at_end = cursor == value.len();
            let row = self.selected.and_then(|at| self.rows.get(at));
            let taken = row.and_then(Row::text).filter(|text| at_end && *text != value);
            match taken.map(str::to_owned) {
                Some(text) => text,
                None if at_end && selection.is_empty() && self.step_chat_in(1, cx) => return,
                None => return cx.propagate(),
            }
        };
        let end = text.len();
        self.input.update(cx, |input, cx| {
            input.set_value(text.clone(), window, cx);
            input.set_selected_range(end..end, cx);
        });
        (self.typed, self.autofilled) = (text, None);
        self.requery(cx);
    }

    /// Forgets the picked row's entry, if it shows one; otherwise ⇧⌫ edits the field.
    pub(super) fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let entry = self
            .selected
            .and_then(|at| self.rows.get(at)?.entry.clone());
        let Some((kind, text)) = entry else {
            return cx.propagate();
        };
        self.remove(kind, &text, cx);
    }

    /// Forgets the history's entry of `kind` with `text`, the pick staying where it was.
    pub(super) fn remove(&mut self, kind: history::Kind, text: &str, cx: &mut Context<Self>) {
        let selected = self.selected;
        history::remove(kind, text, cx);
        self.refresh(cx);
        self.selected = selected.and_then(|at| stepped(Some(at), 0, self.rows.len()));
    }

    /// ⌘L again: the field's text all selected, as an address bar's is.
    pub(super) fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.select_all(window, cx));
    }

    /// Picks row `at`, or with none picked opens an empty tab of the kind: the launcher closes and
    /// the window behind does it.
    pub(super) fn pick(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed.trim().to_owned();
        let row = at.and_then(|at| self.rows.get(at));
        let act = match row {
            Some(row) => row.act.clone(),
            None if self.kind == Kind::Worktree => Act::StartWorktree(typed.clone()),
            None if self.kind == Kind::Browser && self.page.is_some() => return,
            None if typed.is_empty() || self.kind.opens_as_it_is() => Act::Empty(self.kind),
            None => return,
        };
        let learned = match (row.and_then(|row| row.entry.clone()), &act) {
            (Some((kind, text)), _) => Some((kind, text)),
            (None, Act::Switch(pane)) => (self.here.tabs.iter())
                .find(|tab| tab.pane == *pane && !tab.url.is_empty())
                .map(|tab| (history::Kind::Page, tab.url.clone())),
            _ => None,
        };
        if let Some((kind, text)) = learned {
            history::picked(kind, &typed, &text, cx);
        }
        self.picked = true;
        let (shell, behind, place) = (self.shell.clone(), self.behind, self.here.place.clone());
        let page = self.page.as_ref().map(|page| page.pane);
        let opens = self.here.opens;
        match self.seat {
            Seat::Floating => {
                modal::dismiss(window, cx);
                super::act::launch(&shell, behind, act, (&place, page, opens), cx);
            }
            Seat::Pane(seat) => window.defer(cx, move |window, cx| {
                super::act::launch_in(&shell, act, (&place, page, opens), window, cx);
                (shell.update(cx, |shell, cx| {
                    (shell.shared)
                        .update(cx, |shared, cx| shared.launcher_left(shell.win, seat, cx));
                }))
                .ok();
            }),
        }
    }

    /// What has the keyboard in it: its field.
    pub fn focus_handle(&self, cx: &App) -> gpui_kit::FocusHandle {
        self.input.focus_handle(cx)
    }
}
