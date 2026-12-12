//! What Compose says as it brings a project's services up with `--progress json`
//! (`docs/cloud.md` 6.1, 6.3): a JSON object a line, read for how many bytes of its images' layers
//! its pulls have fetched of all they will, once each layer it's to fetch has said how big it is;
//! and for what it said in words, which is what a failure shows: its log's warnings, the error it
//! ended with, a build's own lines, which Docker's builder passes through it in base64, and each
//! line that isn't its JSON. What it says of each image, network and container as it goes is its
//! progress, and left out.

use std::collections::HashMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use koyo_workspace_control::Count;
use serde::Deserialize;

/// A layer's phase while it downloads, which says how many of its bytes are fetched.
const DOWNLOADING: &str = "Downloading";
/// A layer's phases once its download is over: Docker's, which Compose passes on.
const FETCHED: [&str; 5] = [
    "Verifying Checksum",
    "Download complete",
    "Extracting",
    "Pull complete",
    "Already exists",
];

/// A line of Compose's JSON.
#[derive(Deserialize)]
#[serde(untagged)]
enum Said {
    /// The error it ended with.
    Failed { message: String },
    /// A line of its log.
    Logged { msg: String },
    /// What a build's steps printed, as Docker's builder says it.
    Built { logs: Vec<Printed> },
    /// How an image, a layer, a network or a container goes; or, its `tail`, a sentence.
    Event(Event),
}

/// Some of what a build's step printed, in base64.
#[derive(Deserialize)]
struct Printed {
    data: Option<String>,
}

/// How something Compose is at goes: a layer of an image it pulls has the image as its parent.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Event {
    id: String,
    parent_id: String,
    text: String,
    current: u64,
    total: u64,
    tail: bool,
}

/// A layer, as far as its pull said it is: how big it is, how many of its bytes it said it
/// downloaded, and whether its download is over.
#[derive(Default)]
struct Layer {
    total: u64,
    current: u64,
    fetched: bool,
}

/// What Compose has said so far.
#[derive(Default)]
pub struct Log {
    /// The layers of its pulls, by their ids.
    layers: HashMap<String, Layer>,
    said: String,
}

impl Log {
    /// Reads `line`, a line Compose said: how many bytes of its images' layers are fetched of
    /// all they will be, once each layer it's to fetch has said how big it is.
    pub fn read(&mut self, line: &str) -> Option<Count> {
        match serde_json::from_str(line) {
            Ok(Said::Failed { message }) => self.say(&message),
            Ok(Said::Logged { msg }) => self.say(&msg),
            Ok(Said::Built { logs }) => {
                for data in logs.into_iter().filter_map(|printed| printed.data) {
                    if let Ok(bytes) = STANDARD.decode(data) {
                        self.said.push_str(&String::from_utf8_lossy(&bytes));
                    }
                }
            }
            Ok(Said::Event(event)) if event.tail => self.say(&event.text),
            Ok(Said::Event(event)) if !event.parent_id.is_empty() => self.layer(event),
            Ok(Said::Event(_)) => {}
            Err(_) => self.say(line),
        }
        self.count()
    }

    /// What Compose said in words, a line each.
    pub fn said(&self) -> &str {
        self.said.trim_end()
    }

    /// Notes how far the layer `event` is of goes: how big it is once it says, the bytes it's
    /// downloaded, never fewer than it said before, as Compose's own bar keeps them, and that
    /// its download is over.
    fn layer(&mut self, event: Event) {
        let layer = self.layers.entry(event.id).or_default();
        layer.total = layer.total.max(event.total);
        if event.text == DOWNLOADING {
            layer.current = layer.current.max(event.current);
        } else if FETCHED.contains(&event.text.as_str()) {
            layer.fetched = true;
        }
    }

    /// How many bytes of the layers are fetched of all of theirs: of a layer downloading, the
    /// bytes it said; of one whose download is over, all of them. Nothing while a layer to fetch
    /// hasn't said how big it is, as Compose's own bar says no bytes then.
    fn count(&self) -> Option<Count> {
        let mut count = Count { done: 0, of: 0 };
        for layer in self.layers.values() {
            if layer.total == 0 && !layer.fetched {
                return None;
            }
            count.done += if layer.fetched { layer.total } else { layer.current };
            count.of += layer.total;
        }
        (count.of > 0).then_some(count)
    }

    /// Notes `words` as said, on a line of their own.
    fn say(&mut self, words: &str) {
        if !self.said.is_empty() && !self.said.ends_with('\n') {
            self.said.push('\n');
        }
        self.said.push_str(words);
        self.said.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_of_layers_pulled_count_against_all_of_theirs_once_each_says_how_big_it_is() {
        let mut log = Log::default();
        let mut read = |line: &str| log.read(line);
        let count = |done, of| Some(Count { done, of });
        let pulling = r#"{"id":"Image nginx:1.27-alpine","status":"Working","text":"Pulling"}"#;
        assert_eq!(read(pulling), None);
        let line = r#"{"id":"6e771e15690e","parent_id":"Image nginx:1.27-alpine","status":"Working","text":"Pulling fs layer","details":"0B"}"#;
        assert_eq!(read(line), None);
        let line = r#"{"id":"9994ea1088e3","parent_id":"Image nginx:1.27-alpine","status":"Working","text":"Pulling fs layer","details":"0B"}"#;
        assert_eq!(read(line), None);
        let line = r#"{"id":"9994ea1088e3","parent_id":"Image nginx:1.27-alpine","status":"Working","text":"Waiting","details":"0B"}"#;
        assert_eq!(read(line), None);
        let line = r#"{"id":"6e771e15690e","parent_id":"Image nginx:1.27-alpine","status":"Working","text":"Downloading","details":"49.15kB","current":49152,"total":3993029,"percent":1}"#;
        assert_eq!(read(line), None, "a layer waiting hasn't said how big it is");
        let line = r#"{"id":"6e771e15690e","parent_id":"Image nginx:1.27-alpine","status":"Working","text":"Verifying Checksum","details":"0B"}"#;
        assert_eq!(read(line), None);
        let line = r#"{"id":"9994ea1088e3","parent_id":"Image nginx:1.27-alpine","status":"Working","text":"Downloading","details":"164.7kB","current":164744,"total":16025223,"percent":1}"#;
        assert_eq!(read(line), count(4_157_773, 20_018_252), "a layer verified is fetched");
        let line = r#"{"id":"6e771e15690e","parent_id":"Image nginx:1.27-alpine","status":"Working","text":"Extracting","details":"65.54kB","current":65536,"total":3993029,"percent":1}"#;
        assert_eq!(read(line), count(4_157_773, 20_018_252), "extracting fetches nothing");
        let line = r#"{"id":"9994ea1088e3","parent_id":"Image nginx:1.27-alpine","status":"Working","text":"Downloading","details":"11.46MB","current":11462536,"total":16025223,"percent":71}"#;
        assert_eq!(read(line), count(15_455_565, 20_018_252));
        let line = r#"{"id":"9994ea1088e3","parent_id":"Image nginx:1.27-alpine","status":"Done","text":"Download complete","details":"0B","percent":100}"#;
        assert_eq!(read(line), count(20_018_252, 20_018_252));
        let line = r#"{"id":"9994ea1088e3","parent_id":"Image nginx:1.27-alpine","status":"Done","text":"Pull complete","details":"0B","percent":100}"#;
        assert_eq!(read(line), count(20_018_252, 20_018_252));
        let line = r#"{"id":"Container pull-web-1","status":"Done","text":"Healthy"}"#;
        assert_eq!(read(line), count(20_018_252, 20_018_252), "what's pulled stays fetched");
        assert_eq!(log.said(), "", "its progress isn't said");
    }

    #[test]
    fn what_compose_said_reads_as_its_warnings_a_build_s_lines_and_the_error_it_ended_with() {
        let said = |lines: &[&str]| {
            let mut log = Log::default();
            for line in lines {
                assert_eq!(log.read(line), None);
            }
            log.said().to_owned()
        };
        let denied = said(&[
            r#"{"level":"warning","msg":"/work/v5/denied/compose.yml: the attribute `version` is obsolete, it will be ignored, please remove it to avoid potential confusion","time":"2026-12-11T20:12:31Z"}"#,
            r#"{"id":"Image koyo-fixture/absent:1","status":"Working","text":"Pulling"}"#,
            r#"{"id":"Image koyo-fixture/absent:1","status":"Error","text":"Error","details":"pull access denied for koyo-fixture/absent, repository does not exist or may require 'docker login'"}"#,
            r#"{"error":true,"message":"Error response from daemon: pull access denied for koyo-fixture/absent, repository does not exist or may require 'docker login'"}"#,
        ]);
        let warning = "/work/v5/denied/compose.yml: the attribute `version` is obsolete, it will be ignored, please remove it to avoid potential confusion";
        let error = "Error response from daemon: pull access denied for koyo-fixture/absent, repository does not exist or may require 'docker login'";
        assert_eq!(denied, format!("{warning}\n{error}"));

        let built = said(&[
            r#"{"id":"Image build-app","status":"Working","text":"Building"}"#,
            r#"{"vertexes":[{"digest":"sha256:9e74233a370c7529c79dd9f5c0cc07c098af58629d8d6186a3e0125e418f5572","name":"[internal] load local bake definitions","started":"2026-12-11T20:11:13.314262305Z"}]}"#,
            r#"{"logs":[{"vertex":"sha256:8a188b172a69f2697591402219013be7853cafcc9ba75e7faf13ad0ed7685d9a","stream":1,"data":"YnVpbGRpbmcgdGhlIGFwcAo=","timestamp":"2026-12-11T20:11:16.289262875Z"}]}"#,
            r#"{"logs":[{"vertex":"sha256:8a188b172a69f2697591402219013be7853cafcc9ba75e7faf13ad0ed7685d9a","stream":2,"data":"bnBtIEVSUiBtaXNzaW5nIHNjcmlwdDogY2kK","timestamp":"2026-12-11T20:11:16.28929925Z"}]}"#,
            r#"{"error":true,"message":"Dockerfile:2\n\n--------------------\n\n   1 |     FROM busybox:1.37\n\n   2 | >>> RUN echo building the app && echo npm ERR missing script: ci >&2 && exit 1\n\n   3 |     \n\n--------------------\n\nfailed to solve: process \"/bin/sh -c echo building the app && echo npm ERR missing script: ci >&2 && exit 1\" did not complete successfully: exit code: 1\n"}"#,
        ]);
        assert!(built.starts_with("building the app\nnpm ERR missing script: ci\nDockerfile:2\n"), "{built}");
        assert!(built.contains("\n   2 | >>> RUN echo building the app && echo npm ERR"), "{built}");
        assert!(built.ends_with("did not complete successfully: exit code: 1"), "{built}");

        let unplugged = said(&["docker: 'compose' is not a docker command."]);
        assert_eq!(unplugged, "docker: 'compose' is not a docker command.");
    }
}
