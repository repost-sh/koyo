//! What Nix says as it runs with `--log-format internal-json` (`docs/cloud.md` 6.1, 6.3): a JSON
//! object a line after `@nix `, read for how many store paths it has fetched and built of all it
//! says it will, as its own progress bar counts them, and for what it said, its messages and its
//! builds' lines, colours left out, which is what a failure shows.

use std::collections::HashMap;

use koyo_workspace_control::Count;
use serde::Deserialize;

/// What starts a line of Nix's JSON.
const PREFIX: &str = "@nix ";
/// Nix's activity of copying paths, from a binary cache as much as anywhere.
const COPY_PATHS: u64 = 103;
/// Nix's activity of building derivations.
const BUILDS: u64 = 104;
/// A result that says how far an activity is: done, expected, running, failed.
const PROGRESS: u64 = 105;
/// A result that says how many of an activity type an activity expects.
const SET_EXPECTED: u64 = 106;
/// A result that's a line a build printed.
const BUILD_LOG_LINE: u64 = 101;
/// The quietest message level said: Nix's errors, warnings, notices and information.
const INFO: u64 = 3;

/// A line of Nix's JSON.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum Said {
    Start {
        id: u64,
        #[serde(rename = "type")]
        kind: u64,
    },
    Stop {
        id: u64,
    },
    Result {
        id: u64,
        #[serde(rename = "type")]
        kind: u64,
        #[serde(default)]
        fields: Vec<serde_json::Value>,
    },
    Msg {
        level: u64,
        msg: String,
    },
    #[serde(other)]
    Other,
}

/// An activity under way, as far as it said it is.
#[derive(Default)]
struct Activity {
    kind: u64,
    done: u64,
    expected: u64,
    /// What it expects of each counted activity type.
    expects: HashMap<u64, u64>,
}

/// What Nix has said so far.
#[derive(Default)]
pub struct Log {
    activities: HashMap<u64, Activity>,
    /// What the activities that stopped did, by type.
    stopped: HashMap<u64, u64>,
    said: String,
}

impl Log {
    /// Reads `line`, a line Nix said: how many paths are fetched and built of all it said it
    /// will, once it said any will be.
    pub fn read(&mut self, line: &str) -> Option<Count> {
        let Some(json) = line.strip_prefix(PREFIX) else {
            self.say(line);
            return None;
        };
        match serde_json::from_str(json) {
            Ok(Said::Start { id, kind }) => {
                let activity = Activity {
                    kind,
                    ..Activity::default()
                };
                self.activities.insert(id, activity);
            }
            Ok(Said::Stop { id }) => {
                if let Some(stopped) = self.activities.remove(&id) {
                    *self.stopped.entry(stopped.kind).or_default() += stopped.done;
                }
            }
            Ok(Said::Result { id, kind, fields }) => self.result(id, kind, &fields),
            Ok(Said::Msg { level, msg }) if level <= INFO => self.say(&msg),
            Ok(Said::Msg { .. } | Said::Other) => {}
            Err(_) => self.say(line),
        }
        self.count()
    }

    /// What Nix said, its messages and its builds' lines, a line each, colours left out.
    pub fn said(&self) -> &str {
        self.said.trim_end()
    }

    fn result(&mut self, id: u64, kind: u64, fields: &[serde_json::Value]) {
        let number = |at: usize| fields.get(at).and_then(serde_json::Value::as_u64);
        match kind {
            BUILD_LOG_LINE => {
                if let Some(line) = fields.first().and_then(serde_json::Value::as_str) {
                    self.say(line);
                }
            }
            PROGRESS => {
                if let (Some(activity), Some(done), Some(expected)) =
                    (self.activities.get_mut(&id), number(0), number(1))
                {
                    activity.done = done;
                    activity.expected = expected;
                }
            }
            SET_EXPECTED => {
                if let (Some(activity), Some(of), Some(expected)) =
                    (self.activities.get_mut(&id), number(0), number(1))
                {
                    activity.expects.insert(of, expected);
                }
            }
            _ => {}
        }
    }

    /// How many paths are copied and built of all Nix said it would, as its progress bar counts
    /// them: of each type, those its stopped activities did and its running ones say they did;
    /// of all, the most of what they say they expect and what the others expect of them.
    fn count(&self) -> Option<Count> {
        let mut count = Count { done: 0, of: 0 };
        for kind in [COPY_PATHS, BUILDS] {
            let stopped = self.stopped.get(&kind).copied().unwrap_or(0);
            let running = self.activities.values().filter(|activity| activity.kind == kind);
            let done = stopped + running.clone().map(|activity| activity.done).sum::<u64>();
            let expected = stopped + running.map(|activity| activity.expected).sum::<u64>();
            let expects = (self.activities.values())
                .filter_map(|activity| activity.expects.get(&kind))
                .sum::<u64>();
            count.done += done;
            count.of += expected.max(expects);
        }
        (count.of > 0).then_some(count)
    }

    /// Notes `words` as said, colours left out.
    fn say(&mut self, words: &str) {
        self.said.push_str(&uncoloured(words));
        self.said.push('\n');
    }
}

/// `words` without the escapes that colour them.
fn uncoloured(words: &str) -> String {
    let mut plain = String::with_capacity(words.len());
    let mut chars = words.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            plain.push(c);
            continue;
        }
        if chars.next() == Some('[') {
            for ended in chars.by_ref() {
                if ('@'..='~').contains(&ended) {
                    break;
                }
            }
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_fetched_and_built_count_against_all_nix_says_it_will_and_what_it_said_reads_plain() {
        let mut log = Log::default();
        let mut read = |line: &str| log.read(line);
        let count = |done, of| Some(Count { done, of });
        assert_eq!(read(r#"@nix {"action":"start","id":1,"level":0,"type":102,"text":""}"#), None);
        let fetching = r#"@nix {"action":"start","id":2,"level":0,"type":112,"text":"fetching"}"#;
        assert_eq!(read(fetching), None, "evaluating: nothing said of how much there is");
        assert_eq!(read(r#"@nix {"action":"result","id":1,"type":106,"fields":[103,12]}"#), count(0, 12));
        assert_eq!(read(r#"@nix {"action":"result","id":1,"type":106,"fields":[104,2]}"#), count(0, 14));
        assert_eq!(read(r#"@nix {"action":"start","id":3,"level":4,"type":103,"text":""}"#), count(0, 14));
        assert_eq!(read(r#"@nix {"action":"result","id":3,"type":105,"fields":[5,12,3,0]}"#), count(5, 14));
        assert_eq!(read(r#"@nix {"action":"start","id":4,"level":4,"type":104,"text":""}"#), count(5, 14));
        assert_eq!(read(r#"@nix {"action":"result","id":4,"type":105,"fields":[1,3,1,0]}"#), count(6, 15));
        assert_eq!(read(r#"@nix {"action":"stop","id":3}"#), count(6, 15), "what stopped stays done");
        let line = r#"@nix {"action":"result","id":4,"type":101,"fields":["\u001b[1mbuilding\u001b[0m hello"]}"#;
        assert_eq!(read(line), count(6, 15));
        let error = r#"@nix {"action":"msg","level":0,"msg":"\u001b[31;1merror:\u001b[0m flake has no devShells"}"#;
        read(error);
        read(r#"@nix {"action":"msg","level":5,"msg":"evaluating file"}"#);
        read("warning: not JSON");
        assert_eq!(log.said(), "building hello\nerror: flake has no devShells\nwarning: not JSON");
    }
}
