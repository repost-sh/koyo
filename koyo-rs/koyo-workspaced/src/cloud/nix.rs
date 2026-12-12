//! What Nix says as it runs with `--log-format internal-json` (`docs/cloud.md` 6.1, 6.3): a JSON
//! object a line after `@nix `, read for what it said, its messages and its builds' lines, colours
//! left out, which is what a failure shows. How much it has fetched and built is never counted:
//! Nix says how much there is only as it finds out, a realisation at a time, so a count of it
//! goes from full back to empty.

use serde::Deserialize;

/// What starts a line of Nix's JSON.
const PREFIX: &str = "@nix ";
/// A result that's a line a build printed.
const BUILD_LOG_LINE: u64 = 101;
/// The quietest message level said: Nix's errors, warnings, notices and information.
const INFO: u64 = 3;

/// A line of Nix's JSON.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum Said {
    Result {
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

/// What Nix has said so far.
#[derive(Default)]
pub struct Log {
    said: String,
}

impl Log {
    /// Reads `line`, a line Nix said.
    pub fn read(&mut self, line: &str) {
        let Some(json) = line.strip_prefix(PREFIX) else {
            self.say(line);
            return;
        };
        match serde_json::from_str(json) {
            Ok(Said::Result { kind: BUILD_LOG_LINE, fields }) => {
                if let Some(line) = fields.first().and_then(serde_json::Value::as_str) {
                    self.say(line);
                }
            }
            Ok(Said::Msg { level, msg }) if level <= INFO => self.say(&msg),
            Ok(Said::Result { .. } | Said::Msg { .. } | Said::Other) => {}
            Err(_) => self.say(line),
        }
    }

    /// What Nix said, its messages and its builds' lines, a line each, colours left out.
    pub fn said(&self) -> &str {
        self.said.trim_end()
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
    fn what_nix_said_reads_plain_its_messages_and_builds_lines() {
        let mut log = Log::default();
        log.read(r#"@nix {"action":"start","id":4,"level":4,"type":104,"text":""}"#);
        log.read(r#"@nix {"action":"result","id":4,"type":105,"fields":[1,3,1,0]}"#);
        log.read(r#"@nix {"action":"result","id":4,"type":101,"fields":["\u001b[1mbuilding\u001b[0m hello"]}"#);
        log.read(r#"@nix {"action":"stop","id":4}"#);
        log.read(r#"@nix {"action":"msg","level":0,"msg":"\u001b[31;1merror:\u001b[0m flake has no devShells"}"#);
        log.read(r#"@nix {"action":"msg","level":5,"msg":"evaluating file"}"#);
        log.read("warning: not JSON");
        assert_eq!(log.said(), "building hello\nerror: flake has no devShells\nwarning: not JSON");
    }
}
