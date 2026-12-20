//! The settings (`settings.proto`); the branch prefix as the workspace's `Prefix`.

use koyo_proto::app::v1 as pb;
use koyo_proto::workspace::v1 as ws;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use crate::convert::{enumerated, enumeration, given};
use crate::ops::settings::{
    AddressBar, Appearance, BranchPrefix, Devtools, DevtoolsChange, DevtoolsDock, LoosePages,
    SettingsSetInput, SettingsValues, Tabs,
};

enumeration!(Appearance {
    System,
    Light,
    Dark,
});

enumeration!(Tabs => TabBar {
    TopRail => TopRail,
    Sidebar => Sidebar,
});

enumeration!(AddressBar { Page, Sidebar });

enumeration!(LoosePages { PerSpace, Shared });

enumeration!(DevtoolsDock {
    Bottom,
    Left,
    Right,
    Detached,
});

impl From<BranchPrefix> for ws::Prefix {
    fn from(value: BranchPrefix) -> Self {
        use ws::prefix::{Kind, Plain};
        ws::Prefix {
            kind: Some(match value {
                BranchPrefix::GithubUser => Kind::Plain(i32::from(Plain::GithubUser)),
                BranchPrefix::Custom(prefix) => Kind::Custom(prefix),
                BranchPrefix::None => Kind::Plain(i32::from(Plain::None)),
            }),
        }
    }
}

impl TryFrom<ws::Prefix> for BranchPrefix {
    type Error = Invalid;

    fn try_from(value: ws::Prefix) -> Result<Self, Invalid> {
        use ws::prefix::{Kind, Plain};
        Ok(match required(value.kind, "the branch prefix")? {
            Kind::Custom(prefix) => BranchPrefix::Custom(prefix),
            Kind::Plain(plain) => match Plain::try_from(plain) {
                Ok(Plain::GithubUser) => BranchPrefix::GithubUser,
                Ok(Plain::None) => BranchPrefix::None,
                Ok(Plain::Unspecified) | Err(_) => {
                    return Err(Invalid(format!("the branch prefix is {plain}")));
                }
            },
        })
    }
}

impl From<SettingsValues> for pb::Settings {
    fn from(value: SettingsValues) -> Self {
        pb::Settings {
            appearance: i32::from(pb::Appearance::from(value.appearance)),
            tab_bar: i32::from(pb::TabBar::from(value.tabs)),
            address_bar: i32::from(pb::AddressBar::from(value.address_bar)),
            loose_pages: i32::from(pb::LoosePages::from(value.loose_pages)),
            sidebar_open_on_launch: value.sidebar_open_on_launch,
            worktrees_dir: value.worktrees_dir.unwrap_or_default(),
            branch_prefix: Some(value.branch_prefix.into()),
            sidebar_width: value.sidebar_width,
            devtools: Some(pb::Devtools {
                dock: i32::from(pb::DevtoolsDock::from(value.devtools.dock)),
                height: value.devtools.height,
                width: value.devtools.width,
            }),
            dark_theme: value.dark_theme,
            light_theme: value.light_theme,
        }
    }
}

impl TryFrom<pb::Settings> for SettingsValues {
    type Error = Invalid;

    fn try_from(value: pb::Settings) -> Result<Self, Invalid> {
        let devtools = required(value.devtools, "where DevTools open")?;
        Ok(SettingsValues {
            appearance: enumerated::<pb::Appearance, _>(value.appearance, "the appearance")?,
            tabs: enumerated::<pb::TabBar, _>(value.tab_bar, "where tabs are")?,
            address_bar: enumerated::<pb::AddressBar, _>(value.address_bar, "the address bar")?,
            loose_pages: enumerated::<pb::LoosePages, _>(value.loose_pages, "the loose pages")?,
            sidebar_open_on_launch: value.sidebar_open_on_launch,
            worktrees_dir: given(value.worktrees_dir),
            branch_prefix: required(value.branch_prefix, "the branch prefix")?.try_into()?,
            sidebar_width: value.sidebar_width,
            devtools: Devtools {
                dock: enumerated::<pb::DevtoolsDock, _>(devtools.dock, "where DevTools open")?,
                height: devtools.height,
                width: devtools.width,
            },
            dark_theme: value.dark_theme,
            light_theme: value.light_theme,
        })
    }
}

said_as!(
    SettingsValues => settings in GetSettingsResponse,
    SetSettingsResponse,
    FollowSettingsResponse,
);

impl TryFrom<SettingsSetInput> for pb::SetSettingsRequest {
    type Error = Invalid;

    fn try_from(value: SettingsSetInput) -> Result<Self, Invalid> {
        Ok(pb::SetSettingsRequest {
            appearance: value
                .appearance
                .map(|it| i32::from(pb::Appearance::from(it))),
            tab_bar: value.tabs.map(|it| i32::from(pb::TabBar::from(it))),
            address_bar: value
                .address_bar
                .map(|it| i32::from(pb::AddressBar::from(it))),
            loose_pages: value
                .loose_pages
                .map(|it| i32::from(pb::LoosePages::from(it))),
            sidebar_open_on_launch: value.sidebar_open_on_launch,
            worktrees_dir: value.worktrees_dir.map(|dir| pb::WorktreesDir {
                at: Some(match dir {
                    Some(path) => pb::worktrees_dir::At::Path(path),
                    None => pb::worktrees_dir::At::Default(pb::DefaultWorktreesDir {}),
                }),
            }),
            branch_prefix: value.branch_prefix.map(Into::into),
            sidebar_width: value.sidebar_width,
            devtools: value.devtools.map(|change| pb::DevtoolsChange {
                dock: change
                    .dock
                    .map(|dock| i32::from(pb::DevtoolsDock::from(dock))),
                height: change.height,
                width: change.width,
            }),
            dark_theme: value.dark_theme,
            light_theme: value.light_theme,
        })
    }
}

impl TryFrom<pb::SetSettingsRequest> for SettingsSetInput {
    type Error = Invalid;

    fn try_from(value: pb::SetSettingsRequest) -> Result<Self, Invalid> {
        Ok(SettingsSetInput {
            appearance: changed::<pb::Appearance, _>(value.appearance, "the appearance")?,
            tabs: changed::<pb::TabBar, _>(value.tab_bar, "where tabs are")?,
            address_bar: changed::<pb::AddressBar, _>(value.address_bar, "the address bar")?,
            loose_pages: changed::<pb::LoosePages, _>(value.loose_pages, "the loose pages")?,
            sidebar_open_on_launch: value.sidebar_open_on_launch,
            worktrees_dir: (value.worktrees_dir)
                .map(|dir| match required(dir.at, "where worktrees go")? {
                    pb::worktrees_dir::At::Path(path) => Ok::<_, Invalid>(Some(path)),
                    pb::worktrees_dir::At::Default(pb::DefaultWorktreesDir {}) => Ok(None),
                })
                .transpose()?,
            branch_prefix: value.branch_prefix.map(TryInto::try_into).transpose()?,
            sidebar_width: value.sidebar_width,
            devtools: (value.devtools)
                .map(|change| -> Result<DevtoolsChange, Invalid> {
                    Ok(DevtoolsChange {
                        dock: changed::<pb::DevtoolsDock, _>(change.dock, "where DevTools open")?,
                        height: change.height,
                        width: change.width,
                    })
                })
                .transpose()?,
            dark_theme: value.dark_theme,
            light_theme: value.light_theme,
        })
    }
}

/// The value a patch's field names, when it names one: one it names that the schema doesn't
/// know, or the one that says nothing, is [`Invalid`].
fn changed<P, D>(value: Option<i32>, name: &str) -> Result<Option<D>, Invalid>
where
    P: TryFrom<i32>,
    P::Error: std::fmt::Display,
    D: TryFrom<P, Error = Invalid>,
{
    value
        .map(|value| enumerated::<P, D>(value, name))
        .transpose()
}
