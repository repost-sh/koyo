//! The browser's pages (`browser.proto`): what they are and what's read of them; acting on them
//! (`acts`); what they logged and loaded (`heard`); their size (`viewport`).

mod acts;
mod heard;
mod viewport;

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use crate::convert::json;
use crate::convert::{all, chosen, enumerated, enumeration, given, number, read_all};
use crate::ops::browser::{
    BrowserEvalInput, BrowserEvalOutput, BrowserListOutput, BrowserReadInput, BrowserReadOutput,
    BrowserScreenshotInput, BrowserScreenshotOutput, BrowserSnapshotInput, BrowserSnapshotOutput,
    BrowserWaitInput, BrowserWaitOutput, Consent, ConsoleLevel, ImageFormat, PageInfo, PageOwner,
    PagePlace, ReadFormat, WaitFor,
};

enumeration!(ReadFormat {
    Text,
    Markdown,
    Html,
});

enumeration!(ImageFormat { Png, Jpeg });

enumeration!(ConsoleLevel {
    Debug,
    Log,
    Info,
    Warning,
    Error,
});

impl From<PageInfo> for pb::Page {
    fn from(value: PageInfo) -> Self {
        use pb::page::Whose;
        let PageOwner {
            worktree,
            place,
            persons,
            consent,
        } = value.whose;
        let whose = if persons {
            Whose::Persons(pb::PersonsPage {
                place: i32::from(match place {
                    PagePlace::Pinned => pb::PagePlace::Pinned,
                    PagePlace::Loose => pb::PagePlace::Loose,
                    PagePlace::Worktree => pb::PagePlace::Unspecified,
                }),
                consented: consent == Consent::Granted,
            })
        } else {
            Whose::Worktree(worktree.unwrap_or_default())
        };
        pb::Page {
            pane: value.pane,
            url: value.url,
            title: value.title,
            loading: value.loading,
            open: value.open,
            on_screen: value.on_screen,
            whose: Some(whose),
            controller: value.controller.map(Into::into),
            viewport: Some(value.viewport.into()),
            dialog: value.dialog.map(Into::into),
        }
    }
}

impl TryFrom<pb::Page> for PageInfo {
    type Error = Invalid;

    fn try_from(value: pb::Page) -> Result<Self, Invalid> {
        use pb::page::Whose;
        let whose = match required(value.whose, "whose page it is")? {
            Whose::Worktree(worktree) => PageOwner {
                worktree: Some(worktree),
                place: PagePlace::Worktree,
                persons: false,
                consent: Consent::None,
            },
            Whose::Persons(page) => PageOwner {
                worktree: None,
                place: match pb::PagePlace::try_from(page.place) {
                    Ok(pb::PagePlace::Pinned) => PagePlace::Pinned,
                    Ok(pb::PagePlace::Loose) => PagePlace::Loose,
                    Ok(pb::PagePlace::Unspecified) | Err(_) => {
                        return Err(Invalid("the person's page is in no place".to_owned()));
                    }
                },
                persons: true,
                consent: if page.consented {
                    Consent::Granted
                } else {
                    Consent::None
                },
            },
        };
        Ok(PageInfo {
            pane: value.pane,
            url: value.url,
            title: value.title,
            loading: value.loading,
            open: value.open,
            on_screen: value.on_screen,
            whose,
            controller: value.controller.map(TryInto::try_into).transpose()?,
            viewport: required(value.viewport, "the page's viewport")?.try_into()?,
            dialog: value.dialog.map(TryInto::try_into).transpose()?,
        })
    }
}

impl From<BrowserListOutput> for pb::ListPagesResponse {
    fn from(value: BrowserListOutput) -> Self {
        pb::ListPagesResponse {
            pages: all(value.pages),
        }
    }
}

impl TryFrom<pb::ListPagesResponse> for BrowserListOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListPagesResponse) -> Result<Self, Invalid> {
        Ok(BrowserListOutput {
            pages: read_all(value.pages)?,
        })
    }
}

impl TryFrom<BrowserReadInput> for pb::ReadPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserReadInput) -> Result<Self, Invalid> {
        Ok(pb::ReadPageRequest {
            pane: value.pane.unwrap_or_default(),
            format: number::<_, pb::ReadFormat>(value.format),
            selector: value.selector.unwrap_or_default(),
            limit: value.limit.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ReadPageRequest> for BrowserReadInput {
    type Error = Invalid;

    fn try_from(value: pb::ReadPageRequest) -> Result<Self, Invalid> {
        Ok(BrowserReadInput {
            pane: given(value.pane),
            format: chosen::<pb::ReadFormat, _>(value.format, "a format")?,
            selector: given(value.selector),
            limit: given(value.limit),
        })
    }
}

impl From<BrowserReadOutput> for pb::ReadPageResponse {
    fn from(value: BrowserReadOutput) -> Self {
        pb::ReadPageResponse {
            pane: value.pane,
            url: value.url,
            title: value.title,
            content: value.content,
            truncated: value.truncated,
        }
    }
}

impl TryFrom<pb::ReadPageResponse> for BrowserReadOutput {
    type Error = Invalid;

    fn try_from(value: pb::ReadPageResponse) -> Result<Self, Invalid> {
        Ok(BrowserReadOutput {
            pane: value.pane,
            url: value.url,
            title: value.title,
            content: value.content,
            truncated: value.truncated,
        })
    }
}

impl TryFrom<BrowserSnapshotInput> for pb::SnapshotPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserSnapshotInput) -> Result<Self, Invalid> {
        Ok(pb::SnapshotPageRequest {
            pane: value.pane.unwrap_or_default(),
            interactive: value.interactive.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::SnapshotPageRequest> for BrowserSnapshotInput {
    type Error = Invalid;

    fn try_from(value: pb::SnapshotPageRequest) -> Result<Self, Invalid> {
        Ok(BrowserSnapshotInput {
            pane: given(value.pane),
            interactive: given(value.interactive),
        })
    }
}

impl From<BrowserSnapshotOutput> for pb::SnapshotPageResponse {
    fn from(value: BrowserSnapshotOutput) -> Self {
        pb::SnapshotPageResponse {
            pane: value.pane,
            url: value.url,
            title: value.title,
            tree: value.tree,
        }
    }
}

impl TryFrom<pb::SnapshotPageResponse> for BrowserSnapshotOutput {
    type Error = Invalid;

    fn try_from(value: pb::SnapshotPageResponse) -> Result<Self, Invalid> {
        Ok(BrowserSnapshotOutput {
            pane: value.pane,
            url: value.url,
            title: value.title,
            tree: value.tree,
        })
    }
}

impl TryFrom<BrowserScreenshotInput> for pb::ScreenshotPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserScreenshotInput) -> Result<Self, Invalid> {
        Ok(pb::ScreenshotPageRequest {
            pane: value.pane.unwrap_or_default(),
            full_page: value.full_page.unwrap_or_default(),
            format: number::<_, pb::ImageFormat>(value.format),
        })
    }
}

impl TryFrom<pb::ScreenshotPageRequest> for BrowserScreenshotInput {
    type Error = Invalid;

    fn try_from(value: pb::ScreenshotPageRequest) -> Result<Self, Invalid> {
        Ok(BrowserScreenshotInput {
            pane: given(value.pane),
            full_page: given(value.full_page),
            format: chosen::<pb::ImageFormat, _>(value.format, "an image's format")?,
        })
    }
}

impl From<BrowserScreenshotOutput> for pb::ScreenshotPageResponse {
    fn from(value: BrowserScreenshotOutput) -> Self {
        pb::ScreenshotPageResponse {
            pane: value.pane,
            url: value.url,
            format: i32::from(pb::ImageFormat::from(value.format)),
            data: value.data.into(),
        }
    }
}

impl TryFrom<pb::ScreenshotPageResponse> for BrowserScreenshotOutput {
    type Error = Invalid;

    fn try_from(value: pb::ScreenshotPageResponse) -> Result<Self, Invalid> {
        Ok(BrowserScreenshotOutput {
            pane: value.pane,
            url: value.url,
            format: enumerated::<pb::ImageFormat, _>(value.format, "an image's format")?,
            data: value.data.into(),
        })
    }
}

impl TryFrom<BrowserEvalInput> for pb::EvaluateInPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserEvalInput) -> Result<Self, Invalid> {
        Ok(pb::EvaluateInPageRequest {
            pane: value.pane.unwrap_or_default(),
            expression: value.expression,
            await_promise: value.await_promise.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::EvaluateInPageRequest> for BrowserEvalInput {
    type Error = Invalid;

    fn try_from(value: pb::EvaluateInPageRequest) -> Result<Self, Invalid> {
        Ok(BrowserEvalInput {
            pane: given(value.pane),
            expression: value.expression,
            await_promise: given(value.await_promise),
        })
    }
}

impl From<BrowserEvalOutput> for pb::EvaluateInPageResponse {
    fn from(value: BrowserEvalOutput) -> Self {
        pb::EvaluateInPageResponse {
            value: Some(json::to_wire(value.value)),
        }
    }
}

impl TryFrom<pb::EvaluateInPageResponse> for BrowserEvalOutput {
    type Error = Invalid;

    fn try_from(value: pb::EvaluateInPageResponse) -> Result<Self, Invalid> {
        Ok(BrowserEvalOutput {
            value: json::from_wire(required(value.value, "the script's value")?),
        })
    }
}

impl TryFrom<BrowserWaitInput> for pb::WaitForPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserWaitInput) -> Result<Self, Invalid> {
        use pb::wait_for_page_request::Until;
        let until = match (value.until, value.value) {
            (WaitFor::Load, None) => Until::Load(pb::PageLoad {}),
            (WaitFor::Load, Some(_)) => {
                return Err(Invalid("waiting for the load takes no `value`".to_owned()));
            }
            (_, None) => return Err(Invalid("give the `value` to wait for".to_owned())),
            (WaitFor::Selector, Some(value)) => Until::Selector(value),
            (WaitFor::Text, Some(value)) => Until::Text(value),
            (WaitFor::Url, Some(value)) => Until::Url(value),
        };
        Ok(pb::WaitForPageRequest {
            pane: value.pane.unwrap_or_default(),
            until: Some(until),
            timeout_ms: value.timeout_ms.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::WaitForPageRequest> for BrowserWaitInput {
    type Error = Invalid;

    fn try_from(value: pb::WaitForPageRequest) -> Result<Self, Invalid> {
        use pb::wait_for_page_request::Until;
        let (until, said) = match required(value.until, "what to wait for")? {
            Until::Load(pb::PageLoad {}) => (WaitFor::Load, None),
            Until::Selector(selector) => (WaitFor::Selector, Some(selector)),
            Until::Text(text) => (WaitFor::Text, Some(text)),
            Until::Url(url) => (WaitFor::Url, Some(url)),
        };
        Ok(BrowserWaitInput {
            pane: given(value.pane),
            until,
            value: said,
            timeout_ms: given(value.timeout_ms),
        })
    }
}

impl From<BrowserWaitOutput> for pb::WaitForPageResponse {
    fn from(value: BrowserWaitOutput) -> Self {
        pb::WaitForPageResponse {
            met: value.met,
            took_ms: value.elapsed_ms,
        }
    }
}

impl TryFrom<pb::WaitForPageResponse> for BrowserWaitOutput {
    type Error = Invalid;

    fn try_from(value: pb::WaitForPageResponse) -> Result<Self, Invalid> {
        Ok(BrowserWaitOutput {
            met: value.met,
            elapsed_ms: value.took_ms,
        })
    }
}
