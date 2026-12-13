//! What the two ends of the Editor's link agree on: Koyo, and the companion extension that
//! runs in the workbench of each worktree's Editor (`koyo-js/koyo-editor`). The extension
//! connects to the socket Koyo listens on, named in its environment, and each end writes one
//! JSON object a line (`koyo_app_control::frame`): the extension says which folder its
//! workbench has open, and Koyo tells it what to show. That's all of it, on purpose: what an
//! editor does is the workbench's own, with its own keys, and Koyo only sends it the file a
//! link names and the person who asks what changed. The extension's half is TypeScript, so the
//! shapes are pinned here by tests on the lines themselves, and the link's version and the
//! variable its socket is named in are the values in the files the extension takes its own
//! from, each a JSON value and a Rust literal both, so the two ends can't say two.

use serde::{Deserialize, Serialize};

/// The link's version, which the extension's first line carries: the extension is a part of
/// the server Koyo ships, so another version is another Koyo's server.
pub const PROTOCOL: u32 = include!(concat!(
    env!("KOYO_CHECKOUT"),
    "/koyo-js/koyo-editor/src/link-version.json"
));

/// The environment variable the server is started with, which its extension hosts inherit:
/// the path of the socket Koyo listens on.
pub const ENV_LINK: &str = include!(concat!(
    env!("KOYO_CHECKOUT"),
    "/koyo-js/koyo-editor/src/link-variable.json"
));

/// What Koyo tells a workbench.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tell {
    /// Open the file at `path` in an editor that stays, the cursor at `line` and `column`,
    /// each counted from 1, and give it the keyboard.
    Open {
        path: String,
        line: Option<u32>,
        column: Option<u32>,
    },
    /// Show what changed since the last commit: the workbench's own Source Control, with the
    /// keyboard.
    Changes {},
}

/// What a workbench says to Koyo.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Said {
    /// Its first line: the link's version it speaks, and the folder its workbench has open.
    Hello { protocol: u32, folder: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(tell: &Tell) -> String {
        serde_json::to_string(tell).expect("a message is JSON")
    }

    #[test]
    fn what_koyo_tells_is_one_object_named_by_its_one_key() {
        let open = Tell::Open {
            path: "/work/app/src/main.rs".into(),
            line: Some(12),
            column: None,
        };
        assert_eq!(
            written(&open),
            "{\"open\":{\"path\":\"/work/app/src/main.rs\",\"line\":12,\"column\":null}}"
        );
        assert_eq!(written(&Tell::Changes {}), "{\"changes\":{}}");
    }

    #[test]
    fn a_workbench_is_known_by_its_hello() {
        assert_eq!(
            serde_json::from_str::<Said>("{\"hello\":{\"protocol\":1,\"folder\":\"/work/app\"}}")
                .ok(),
            Some(Said::Hello {
                protocol: 1,
                folder: "/work/app".into()
            })
        );
        assert!(serde_json::from_str::<Said>("{\"hallo\":{}}").is_err());
    }
}
