//! A new pane, of one kind with that kind's fields alone, and a browser page's size as it opens.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use crate::convert::records::{device_name, orientation};
use crate::convert::{enumerated, given};
use crate::ops::browser::{DeviceName, OpenViewport};
use crate::ops::shared::{OpenKind, PaneSpec};

impl TryFrom<PaneSpec> for pb::NewPane {
    type Error = Invalid;

    fn try_from(spec: PaneSpec) -> Result<Self, Invalid> {
        use pb::new_pane::Shows;
        let PaneSpec {
            kind,
            url,
            file,
            line,
            column,
            terminal,
            name,
            command,
            chat,
            viewport,
        } = spec;
        let browser = url.is_some() || viewport.is_some();
        let editor = file.is_some() || line.is_some() || column.is_some();
        let terminal_given = terminal.is_some() || name.is_some() || command.is_some();
        let alone = |others: bool, what: &str| {
            if others {
                Err(Invalid(format!(
                    "a new {what} takes none of the other kinds' fields"
                )))
            } else {
                Ok(())
            }
        };
        let shows = match kind {
            OpenKind::Terminal => {
                alone(browser || editor || chat.is_some(), "terminal")?;
                Shows::Terminal(pb::TerminalPane {
                    handle: terminal.unwrap_or_default(),
                    name: name.unwrap_or_default(),
                    command: command.unwrap_or_default(),
                })
            }
            OpenKind::Browser => {
                alone(editor || terminal_given || chat.is_some(), "browser page")?;
                let (size, orientation) =
                    (viewport.as_ref().map(page_size).transpose()?).unwrap_or_default();
                Shows::Browser(pb::BrowserPane {
                    url: url.unwrap_or_default(),
                    size,
                    orientation,
                })
            }
            OpenKind::Editor => {
                alone(browser || terminal_given || chat.is_some(), "Editor")?;
                Shows::Editor(pb::EditorPane {
                    file: file.unwrap_or_default(),
                    line: line.unwrap_or_default(),
                    column: column.unwrap_or_default(),
                })
            }
            OpenKind::Chat => {
                alone(browser || editor || terminal_given, "chat")?;
                Shows::Chat(pb::ChatPane {
                    chat: chat.unwrap_or_default(),
                })
            }
            OpenKind::Desktop => {
                alone(
                    browser || editor || terminal_given || chat.is_some(),
                    "agent desktop",
                )?;
                Shows::Desktop(pb::DesktopPane {})
            }
            OpenKind::Device => {
                alone(
                    browser || editor || terminal_given || chat.is_some(),
                    "device",
                )?;
                Shows::Device(pb::DevicePane {})
            }
            OpenKind::Launcher => {
                alone(
                    browser || editor || terminal_given || chat.is_some(),
                    "launcher",
                )?;
                Shows::Launcher(pb::LauncherPane {})
            }
        };
        Ok(pb::NewPane { shows: Some(shows) })
    }
}

impl TryFrom<pb::NewPane> for PaneSpec {
    type Error = Invalid;

    fn try_from(pane: pb::NewPane) -> Result<Self, Invalid> {
        use pb::new_pane::Shows;
        let mut spec = PaneSpec {
            kind: OpenKind::Launcher,
            url: None,
            file: None,
            line: None,
            column: None,
            terminal: None,
            name: None,
            command: None,
            chat: None,
            viewport: None,
        };
        match required(pane.shows, "what the pane shows")? {
            Shows::Terminal(terminal) => {
                spec.kind = OpenKind::Terminal;
                spec.terminal = given(terminal.handle);
                spec.name = given(terminal.name);
                spec.command = given(terminal.command);
            }
            Shows::Browser(browser) => {
                spec.kind = OpenKind::Browser;
                spec.url = given(browser.url);
                spec.viewport = open_viewport(browser.size, browser.orientation)?;
            }
            Shows::Editor(editor) => {
                spec.kind = OpenKind::Editor;
                spec.file = given(editor.file);
                spec.line = given(editor.line);
                spec.column = given(editor.column);
            }
            Shows::Chat(chat) => {
                spec.kind = OpenKind::Chat;
                spec.chat = given(chat.chat);
            }
            Shows::Desktop(pb::DesktopPane {}) => spec.kind = OpenKind::Desktop,
            Shows::Device(pb::DevicePane {}) => spec.kind = OpenKind::Device,
            Shows::Launcher(pb::LauncherPane {}) => spec.kind = OpenKind::Launcher,
        }
        Ok(spec)
    }
}

/// The size and orientation a page opens at, as a new browser pane's: a preset, a size of its
/// own, or the pane filled, and nothing else beside filling it.
fn page_size(viewport: &OpenViewport) -> Result<(Option<pb::PageSize>, i32), Invalid> {
    use pb::page_size::Size;
    let &OpenViewport {
        device,
        width,
        height,
        orientation,
        fill,
    } = viewport;
    let free = width.is_some() || height.is_some();
    let free_size = || {
        Size::Free(pb::FreeSize {
            width: width.unwrap_or_default(),
            height: height.unwrap_or_default(),
        })
    };
    let size = match (fill.unwrap_or_default(), device) {
        (true, None) if !free && orientation.is_none() => Some(Size::Fill(pb::Fill {})),
        (true, _) => {
            return Err(Invalid(
                "a page filling its pane takes nothing else".to_owned(),
            ));
        }
        (false, Some(DeviceName::Responsive)) => Some(free_size()),
        (false, Some(_)) if free => {
            return Err(Invalid("give a device or a size, not both".to_owned()));
        }
        (false, Some(device)) => Some(Size::Device(i32::from(device_name(device)?))),
        (false, None) if free => Some(free_size()),
        (false, None) => None,
    };
    let turned = orientation.map_or(0, |it| i32::from(pb::Orientation::from(it)));
    Ok((size.map(|size| pb::PageSize { size: Some(size) }), turned))
}

/// A new browser pane's size and orientation, as the page's viewport opens at them: none when
/// neither is said.
fn open_viewport(size: Option<pb::PageSize>, turned: i32) -> Result<Option<OpenViewport>, Invalid> {
    use pb::page_size::Size;
    let orientation = orientation(turned)?;
    let mut viewport = OpenViewport {
        device: None,
        width: None,
        height: None,
        orientation,
        fill: None,
    };
    match size
        .map(|size| required(size.size, "the page's size"))
        .transpose()?
    {
        None if orientation.is_none() => return Ok(None),
        None => {}
        Some(Size::Fill(pb::Fill {})) => viewport.fill = Some(true),
        Some(Size::Device(device)) => {
            viewport.device = Some(enumerated::<pb::DeviceName, _>(device, "a device")?);
        }
        Some(Size::Free(free)) => {
            viewport.width = given(free.width);
            viewport.height = given(free.height);
        }
    }
    Ok(Some(viewport))
}
