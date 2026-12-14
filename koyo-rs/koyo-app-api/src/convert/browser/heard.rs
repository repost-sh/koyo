//! What a page heard: its console's messages and the requests it made.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::Invalid;
use koyo_rpc::said_as;

use crate::convert::{enumerated, given, narrow};
use crate::ops::browser::{
    BrowserConsoleOutput, BrowserHeardInput, BrowserNetworkOutput, ConsoleMessage, NetworkRequest,
};

said_as!(
    BrowserHeardInput {
        pane: Option::unwrap_or_default, given;
        clear: Option::unwrap_or_default, given
    } in ReadPageConsoleRequest, ReadPageNetworkRequest
);

/// A time in milliseconds since the epoch, as the engine says it with its fraction, whole.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a time since the epoch in milliseconds is whole, positive and far below u64's end"
)]
fn whole_ms(at: f64) -> u64 {
    at.round() as u64
}

/// A time in milliseconds since the epoch, as the engine's values say it.
#[expect(
    clippy::cast_precision_loss,
    reason = "a time in milliseconds since the epoch is far below where f64 loses whole numbers"
)]
fn engine_ms(at: u64) -> f64 {
    at as f64
}

impl From<BrowserConsoleOutput> for pb::ReadPageConsoleResponse {
    fn from(value: BrowserConsoleOutput) -> Self {
        pb::ReadPageConsoleResponse {
            pane: value.pane,
            url: value.url,
            messages: (value.messages.into_iter())
                .map(|message| pb::ConsoleMessage {
                    level: i32::from(pb::ConsoleLevel::from(message.level)),
                    source: message.source,
                    text: message.text,
                    url: message.url.unwrap_or_default(),
                    line: message.line.unwrap_or_default(),
                    at_ms: whole_ms(message.timestamp),
                })
                .collect(),
            dropped: value.dropped,
        }
    }
}

impl TryFrom<pb::ReadPageConsoleResponse> for BrowserConsoleOutput {
    type Error = Invalid;

    fn try_from(value: pb::ReadPageConsoleResponse) -> Result<Self, Invalid> {
        Ok(BrowserConsoleOutput {
            pane: value.pane,
            url: value.url,
            messages: (value.messages.into_iter())
                .map(|message| {
                    Ok(ConsoleMessage {
                        level: enumerated::<pb::ConsoleLevel, _>(message.level, "a level")?,
                        source: message.source,
                        text: message.text,
                        url: given(message.url),
                        line: given(message.line),
                        timestamp: engine_ms(message.at_ms),
                    })
                })
                .collect::<Result<_, Invalid>>()?,
            dropped: value.dropped,
        })
    }
}

impl From<BrowserNetworkOutput> for pb::ReadPageNetworkResponse {
    fn from(value: BrowserNetworkOutput) -> Self {
        pb::ReadPageNetworkResponse {
            pane: value.pane,
            url: value.url,
            requests: (value.requests.into_iter())
                .map(|request| pb::NetworkRequest {
                    id: request.id,
                    method: request.method,
                    url: request.url,
                    resource_type: request.resource_type.unwrap_or_default(),
                    status: request.status.map_or(0, u32::from),
                    mime_type: request.mime_type.unwrap_or_default(),
                    failed: request.failed.unwrap_or_default(),
                    finished: request.finished,
                    sent_at_ms: whole_ms(request.timestamp),
                })
                .collect(),
            dropped: value.dropped,
        }
    }
}

impl TryFrom<pb::ReadPageNetworkResponse> for BrowserNetworkOutput {
    type Error = Invalid;

    fn try_from(value: pb::ReadPageNetworkResponse) -> Result<Self, Invalid> {
        Ok(BrowserNetworkOutput {
            pane: value.pane,
            url: value.url,
            requests: (value.requests.into_iter())
                .map(|request| {
                    Ok(NetworkRequest {
                        id: request.id,
                        method: request.method,
                        url: request.url,
                        resource_type: given(request.resource_type),
                        status: given(request.status)
                            .map(|status| narrow(status, "an HTTP status"))
                            .transpose()?,
                        mime_type: given(request.mime_type),
                        failed: given(request.failed),
                        finished: request.finished,
                        timestamp: engine_ms(request.sent_at_ms),
                    })
                })
                .collect::<Result<_, Invalid>>()?,
            dropped: value.dropped,
        })
    }
}
