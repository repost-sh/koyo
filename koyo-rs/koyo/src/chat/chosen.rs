//! What a chat is set to run with, and the rules that say what it runs with (`docs/chat.md` 5.3):
//! the composer's chips and app control's chat operations both go by them, so what a tool says
//! of a chat is what its composer shows, which is what runs.

use std::path::Path;

use koyo_agent::ids::ThreadId;
use koyo_agent::methods::{Catalog, CreateParams, Model, UpdateParams};
use koyo_agent::model::{Effort, Mode, Thread, ThreadSummary};

/// What a chat is set to: what's `None` the person's and the agent's settings choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    pub(crate) provider: String,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<Effort>,
    pub(crate) fast: bool,
    pub(crate) permission: Option<Mode>,
    pub(crate) plan: bool,
    pub(crate) context_window: Option<u64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: crate::providers::CLAUDE.to_owned(),
            model: None,
            effort: None,
            fast: false,
            permission: None,
            plan: false,
            context_window: None,
        }
    }
}

impl Settings {
    pub(crate) fn for_provider(provider: impl Into<String>) -> Settings {
        Settings {
            provider: provider.into(),
            ..Settings::default()
        }
    }

    pub(crate) fn of(thread: &Thread) -> Settings {
        Settings {
            provider: thread.provider.clone(),
            model: thread.model.clone(),
            effort: thread.effort,
            fast: thread.fast,
            permission: thread.permission,
            plan: thread.plan,
            context_window: thread.context_window,
        }
    }

    pub(crate) fn of_summary(summary: &ThreadSummary) -> Settings {
        Settings {
            provider: summary.provider.clone(),
            model: summary.model.clone(),
            effort: summary.effort,
            fast: summary.fast,
            permission: summary.permission,
            plan: summary.plan,
            context_window: summary.context_window,
        }
    }

    /// The model these are on, if the catalog lists it: the chosen one, or else the one the
    /// agent's settings run.
    pub(crate) fn model_in<'a>(&self, catalog: &'a Catalog) -> Option<&'a Model> {
        catalog.model(self.model.as_deref())
    }

    /// A chat in the checkout at `cwd` that starts with these on its provider.
    pub(crate) fn to_create(&self, cwd: &Path) -> CreateParams {
        CreateParams {
            cwd: cwd.to_string_lossy().into_owned(),
            provider: (!self.provider.is_empty()).then(|| self.provider.clone()),
            model: self.model.clone(),
            effort: self.effort,
            fast: self.fast,
            permission: self.permission,
            plan: self.plan,
            context_window: self.context_window,
            brief: None,
            additional_directories: Vec::new(),
            agent: None,
        }
    }

    /// What thread `id`, set to these, has to hear to be set to `to`, and nothing else.
    pub(crate) fn changes(&self, to: &Settings, id: ThreadId) -> UpdateParams {
        UpdateParams {
            model: (self.model != to.model).then(|| to.model.clone()),
            effort: (self.effort != to.effort).then_some(to.effort),
            fast: (self.fast != to.fast).then_some(to.fast),
            permission: (self.permission != to.permission).then_some(to.permission),
            plan: (self.plan != to.plan).then_some(to.plan),
            context_window: (self.context_window != to.context_window)
                .then_some(to.context_window),
            ..UpdateParams::of(id)
        }
    }

    /// On `model`, keeping only what it can do: the effort it was on or the nearest below, else
    /// the least it has; Fast if it can; its context window if it offers that size; and a mode
    /// it can't run in, even if only the person's settings chose it, has it ask.
    pub(crate) fn with_model(&mut self, model: &Model, default_mode: Option<Mode>) {
        self.model = Some(model.id.clone());
        self.effort = self.effort.and_then(|effort| model.fitted(effort));
        self.fast &= model.fast;
        self.context_window = self
            .context_window
            .filter(|window| model.context_windows.contains(window));
        if self.permission.or(default_mode) == Some(Mode::Auto) && !model.auto {
            self.permission = Some(Mode::Ask);
        }
    }

    /// The context window active on `model`: the chosen size if supported, else its default.
    pub(crate) fn context_window_on(&self, model: &Model) -> Option<u64> {
        let offered = model.selectable_context_windows();
        let chosen = self
            .context_window
            .filter(|window| offered.contains(window));
        chosen.or_else(|| model.default_context_window())
    }

    /// The effort that shows on `model`, and that the chat takes with its next message: what it
    /// chose, or else `chat_effort`, Koyo's setting for new chats, as near as the model runs.
    /// None if it has no efforts to choose.
    pub(crate) fn effort_on(&self, model: &Model, chat_effort: Effort) -> Option<Effort> {
        model.fitted(self.effort.unwrap_or(chat_effort))
    }

    /// These for a new chat, on a model `catalog` lists, its effort taken now as the composer
    /// takes it with the first message ([`Self::effort_on`]), so what shows is what runs.
    pub(crate) fn settled(mut self, catalog: &Catalog, chat_effort: Effort) -> Settings {
        if let Some(model) = self.model_in(catalog) {
            self.effort = self.effort_on(model, chat_effort);
        }
        self
    }

    /// The mode the chat runs in: what it chose, or else what the person's and the agent's
    /// settings choose, which isn't known until the host says.
    pub(crate) fn mode(&self, catalog: &Catalog) -> Option<Mode> {
        let known = self.permission.is_some() || !catalog.models.is_empty();
        known.then(|| self.mode_by(catalog.default_mode))
    }

    /// The mode the chat runs in where the settings choose `default_mode` for a chat that chose
    /// none: with none of them, the agent asks.
    pub(crate) fn mode_by(&self, default_mode: Option<Mode>) -> Mode {
        self.permission.or(default_mode).unwrap_or(Mode::Ask)
    }

    /// Whether the chat's model can run in Auto, or isn't listed to say it can't.
    pub(crate) fn can_auto(&self, catalog: &Catalog) -> bool {
        self.model_in(catalog).is_none_or(|model| model.auto)
    }
}
