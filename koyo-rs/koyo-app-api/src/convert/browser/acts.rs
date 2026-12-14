//! Acting on a page: navigating it, clicking, typing, keys, scrolling, answering its questions,
//! giving it files, and leasing it.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use crate::convert::{enumerated, enumeration, given, number};
use crate::ops::browser::{
    BrowserClaimInput, BrowserClickInput, BrowserDialogInput, BrowserDuplicateInput,
    BrowserGoInput, BrowserNavigateInput, BrowserPressKeyInput, BrowserScrollInput,
    BrowserTypeInput, BrowserUploadInput, DialogAction, GoAction, Lease, PageInput, PageOutput,
    WaitUntil,
};

enumeration!(WaitUntil => WaitUntil {
    Load => Load,
    None => Start,
});

enumeration!(GoAction => HistoryStep {
    Back => Back,
    Forward => Forward,
    Reload => Reload,
});

enumeration!(DialogAction => DialogAnswer {
    Accept => Accept,
    Dismiss => Dismiss,
});

impl From<PageOutput> for pb::ActedPage {
    fn from(value: PageOutput) -> Self {
        pb::ActedPage {
            pane: value.pane,
            url: value.url,
            title: value.title,
            dialog: value.dialog.map(Into::into),
        }
    }
}

/// The page a page's act answers, and whether it loaded when the act says.
fn page(page: pb::ActedPage, loaded: Option<bool>) -> Result<PageOutput, Invalid> {
    Ok(PageOutput {
        pane: page.pane,
        url: page.url,
        title: page.title,
        loaded,
        dialog: page.dialog.map(TryInto::try_into).transpose()?,
    })
}

impl TryFrom<pb::ActedPage> for PageOutput {
    type Error = Invalid;

    fn try_from(value: pb::ActedPage) -> Result<Self, Invalid> {
        page(value, None)
    }
}

said_as!(
    PageOutput => page in ClickInPageResponse,
    TypeInPageResponse,
    PressKeyInPageResponse,
    ScrollPageResponse,
    AnswerPageDialogResponse,
    UploadToPageResponse,
);

/// The responses of a navigation, which say whether the page loaded, both ways.
macro_rules! loaded_response {
    ($($response:ident),+ $(,)?) => {
        $(
            impl From<PageOutput> for pb::$response {
                fn from(value: PageOutput) -> Self {
                    pb::$response {
                        loaded: value.loaded.unwrap_or_default(),
                        page: Some(value.into()),
                    }
                }
            }

            impl TryFrom<pb::$response> for PageOutput {
                type Error = Invalid;

                fn try_from(value: pb::$response) -> Result<Self, Invalid> {
                    page(required(value.page, "the page")?, Some(value.loaded))
                }
            }
        )+
    };
}

loaded_response!(NavigatePageResponse, NavigatePageHistoryResponse);

impl TryFrom<BrowserNavigateInput> for pb::NavigatePageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserNavigateInput) -> Result<Self, Invalid> {
        Ok(pb::NavigatePageRequest {
            pane: value.pane.unwrap_or_default(),
            url: value.url,
            wait: number::<_, pb::WaitUntil>(value.wait),
            timeout_ms: value.timeout_ms.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::NavigatePageRequest> for BrowserNavigateInput {
    type Error = Invalid;

    fn try_from(value: pb::NavigatePageRequest) -> Result<Self, Invalid> {
        Ok(BrowserNavigateInput {
            pane: given(value.pane),
            url: value.url,
            wait: crate::convert::chosen::<pb::WaitUntil, _>(value.wait, "when to answer")?,
            timeout_ms: given(value.timeout_ms),
        })
    }
}

impl TryFrom<BrowserGoInput> for pb::NavigatePageHistoryRequest {
    type Error = Invalid;

    fn try_from(value: BrowserGoInput) -> Result<Self, Invalid> {
        Ok(pb::NavigatePageHistoryRequest {
            pane: value.pane.unwrap_or_default(),
            step: i32::from(pb::HistoryStep::from(value.action)),
        })
    }
}

impl TryFrom<pb::NavigatePageHistoryRequest> for BrowserGoInput {
    type Error = Invalid;

    fn try_from(value: pb::NavigatePageHistoryRequest) -> Result<Self, Invalid> {
        Ok(BrowserGoInput {
            pane: given(value.pane),
            action: enumerated::<pb::HistoryStep, _>(value.step, "where to go")?,
        })
    }
}

/// An element by its ref or a selector, or neither: both is [`Invalid`].
fn element(
    reference: Option<String>,
    selector: Option<String>,
) -> Result<Option<Element>, Invalid> {
    match (reference, selector) {
        (None, None) => Ok(None),
        (Some(reference), None) => Ok(Some(Element::Ref(reference))),
        (None, Some(selector)) => Ok(Some(Element::Selector(selector))),
        (Some(_), Some(_)) => Err(Invalid("give `ref` or `selector`, not both".to_owned())),
    }
}

/// An element of a page, as a request names it.
enum Element {
    Ref(String),
    Selector(String),
}

impl TryFrom<BrowserClickInput> for pb::ClickInPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserClickInput) -> Result<Self, Invalid> {
        use pb::click_in_page_request::At;
        let at = match (element(value.element, value.selector)?, value.x, value.y) {
            (Some(Element::Ref(reference)), None, None) => At::Element(reference),
            (Some(Element::Selector(selector)), None, None) => At::Selector(selector),
            (None, Some(x), Some(y)) => At::Point(pb::Point { x, y }),
            _ => {
                return Err(Invalid(
                    "give `ref`, `selector`, or both `x` and `y`, one of them".to_owned(),
                ));
            }
        };
        Ok(pb::ClickInPageRequest {
            pane: value.pane.unwrap_or_default(),
            at: Some(at),
            button: number::<_, pb::MouseButton>(value.button),
            count: value.click_count.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ClickInPageRequest> for BrowserClickInput {
    type Error = Invalid;

    fn try_from(value: pb::ClickInPageRequest) -> Result<Self, Invalid> {
        use pb::click_in_page_request::At;
        let mut input = BrowserClickInput {
            pane: given(value.pane),
            element: None,
            selector: None,
            x: None,
            y: None,
            button: crate::convert::chosen::<pb::MouseButton, _>(value.button, "a button")?,
            click_count: given(value.count),
        };
        match required(value.at, "where to click")? {
            At::Element(reference) => input.element = Some(reference),
            At::Selector(selector) => input.selector = Some(selector),
            At::Point(point) => (input.x, input.y) = (Some(point.x), Some(point.y)),
        }
        Ok(input)
    }
}

impl TryFrom<BrowserTypeInput> for pb::TypeInPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserTypeInput) -> Result<Self, Invalid> {
        use pb::type_in_page_request::Into as Field;
        Ok(pb::TypeInPageRequest {
            pane: value.pane.unwrap_or_default(),
            into: element(value.element, value.selector)?.map(|element| match element {
                Element::Ref(reference) => Field::Element(reference),
                Element::Selector(selector) => Field::Selector(selector),
            }),
            text: value.text,
            clear: value.clear.unwrap_or_default(),
            submit: value.submit.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::TypeInPageRequest> for BrowserTypeInput {
    type Error = Invalid;

    fn try_from(value: pb::TypeInPageRequest) -> Result<Self, Invalid> {
        use pb::type_in_page_request::Into as Field;
        let (element, selector) = match value.into {
            None => (None, None),
            Some(Field::Element(reference)) => (Some(reference), None),
            Some(Field::Selector(selector)) => (None, Some(selector)),
        };
        Ok(BrowserTypeInput {
            pane: given(value.pane),
            element,
            selector,
            text: value.text,
            clear: given(value.clear),
            submit: given(value.submit),
        })
    }
}

impl TryFrom<BrowserPressKeyInput> for pb::PressKeyInPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserPressKeyInput) -> Result<Self, Invalid> {
        Ok(pb::PressKeyInPageRequest {
            pane: value.pane.unwrap_or_default(),
            key: value.key,
        })
    }
}

impl TryFrom<pb::PressKeyInPageRequest> for BrowserPressKeyInput {
    type Error = Invalid;

    fn try_from(value: pb::PressKeyInPageRequest) -> Result<Self, Invalid> {
        Ok(BrowserPressKeyInput {
            pane: given(value.pane),
            key: value.key,
        })
    }
}

impl TryFrom<BrowserScrollInput> for pb::ScrollPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserScrollInput) -> Result<Self, Invalid> {
        use pb::scroll_page_request::To;
        let by = value.dx.is_some() || value.dy.is_some();
        let to = match (element(value.element, value.selector)?, by) {
            (None, true) => To::By(pb::Offset {
                dx: value.dx.unwrap_or_default(),
                dy: value.dy.unwrap_or_default(),
            }),
            (Some(Element::Ref(reference)), false) => To::Element(reference),
            (Some(Element::Selector(selector)), false) => To::Selector(selector),
            _ => {
                return Err(Invalid(
                    "give `dx` and `dy`, or `ref` or `selector` to scroll into view".to_owned(),
                ));
            }
        };
        Ok(pb::ScrollPageRequest {
            pane: value.pane.unwrap_or_default(),
            to: Some(to),
        })
    }
}

impl TryFrom<pb::ScrollPageRequest> for BrowserScrollInput {
    type Error = Invalid;

    fn try_from(value: pb::ScrollPageRequest) -> Result<Self, Invalid> {
        use pb::scroll_page_request::To;
        let mut input = BrowserScrollInput {
            pane: given(value.pane),
            dx: None,
            dy: None,
            element: None,
            selector: None,
        };
        match required(value.to, "how far to scroll")? {
            To::By(offset) => (input.dx, input.dy) = (Some(offset.dx), Some(offset.dy)),
            To::Element(reference) => input.element = Some(reference),
            To::Selector(selector) => input.selector = Some(selector),
        }
        Ok(input)
    }
}

impl TryFrom<BrowserDialogInput> for pb::AnswerPageDialogRequest {
    type Error = Invalid;

    fn try_from(value: BrowserDialogInput) -> Result<Self, Invalid> {
        Ok(pb::AnswerPageDialogRequest {
            pane: value.pane.unwrap_or_default(),
            answer: i32::from(pb::DialogAnswer::from(value.action)),
            text: value.text,
        })
    }
}

impl TryFrom<pb::AnswerPageDialogRequest> for BrowserDialogInput {
    type Error = Invalid;

    fn try_from(value: pb::AnswerPageDialogRequest) -> Result<Self, Invalid> {
        Ok(BrowserDialogInput {
            pane: given(value.pane),
            action: enumerated::<pb::DialogAnswer, _>(value.answer, "the answer")?,
            text: value.text,
        })
    }
}

impl TryFrom<BrowserUploadInput> for pb::UploadToPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserUploadInput) -> Result<Self, Invalid> {
        use pb::upload_to_page_request::Input;
        Ok(pb::UploadToPageRequest {
            pane: value.pane.unwrap_or_default(),
            paths: value.paths,
            input: element(value.element, value.selector)?.map(|element| match element {
                Element::Ref(reference) => Input::Element(reference),
                Element::Selector(selector) => Input::Selector(selector),
            }),
        })
    }
}

impl TryFrom<pb::UploadToPageRequest> for BrowserUploadInput {
    type Error = Invalid;

    fn try_from(value: pb::UploadToPageRequest) -> Result<Self, Invalid> {
        use pb::upload_to_page_request::Input;
        let (element, selector) = match value.input {
            None => (None, None),
            Some(Input::Element(reference)) => (Some(reference), None),
            Some(Input::Selector(selector)) => (None, Some(selector)),
        };
        Ok(BrowserUploadInput {
            pane: given(value.pane),
            paths: value.paths,
            element,
            selector,
        })
    }
}

impl TryFrom<BrowserClaimInput> for pb::ClaimPageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserClaimInput) -> Result<Self, Invalid> {
        Ok(pb::ClaimPageRequest {
            pane: value.pane.unwrap_or_default(),
            takeover: value.takeover.unwrap_or_default(),
            reason: value.reason.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ClaimPageRequest> for BrowserClaimInput {
    type Error = Invalid;

    fn try_from(value: pb::ClaimPageRequest) -> Result<Self, Invalid> {
        Ok(BrowserClaimInput {
            pane: given(value.pane),
            takeover: given(value.takeover),
            reason: given(value.reason),
        })
    }
}

impl TryFrom<PageInput> for pb::ReleasePageRequest {
    type Error = Invalid;

    fn try_from(value: PageInput) -> Result<Self, Invalid> {
        Ok(pb::ReleasePageRequest {
            pane: value.pane.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ReleasePageRequest> for PageInput {
    type Error = Invalid;

    fn try_from(value: pb::ReleasePageRequest) -> Result<Self, Invalid> {
        Ok(PageInput {
            pane: given(value.pane),
        })
    }
}

said_as!(Lease => lease in ClaimPageResponse, ReleasePageResponse);
said_as!(Lease { pane; held } in Lease);

impl TryFrom<BrowserDuplicateInput> for pb::DuplicatePageRequest {
    type Error = Invalid;

    fn try_from(value: BrowserDuplicateInput) -> Result<Self, Invalid> {
        Ok(pb::DuplicatePageRequest {
            pane: value.pane,
            reason: value.reason.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::DuplicatePageRequest> for BrowserDuplicateInput {
    type Error = Invalid;

    fn try_from(value: pb::DuplicatePageRequest) -> Result<Self, Invalid> {
        Ok(BrowserDuplicateInput {
            pane: value.pane,
            reason: given(value.reason),
        })
    }
}
