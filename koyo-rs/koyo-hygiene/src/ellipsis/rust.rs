use std::path::{Path, PathBuf};

use crate::shipped::{Code, File, Token};

use super::{Spot, spots_in};

/// What one Rust file of a shipped build holds for the check, by its path in the checkout.
pub struct Read {
    pub path: String,
    pub spots: Vec<Spot>,
    /// The scripts the file carries, by `include_str!`, by their paths in the checkout.
    pub scripts: Vec<PathBuf>,
}

/// Where what's written between a pair of brackets goes, as the code before them says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Goes {
    /// As far as the code says, wherever the code around it sends it, a person maybe.
    OnWith,
    /// Into a log, through the `log` crate's macros, or to another program, as an argument
    /// handed to `arg` or `args`: nowhere a person reads.
    Away,
    /// Into the build itself, as the file `include_str!` names.
    Included,
}

/// The ellipses in the strings of one file of a shipped build, and the scripts it carries.
pub fn read(file: &File, text: &str, code: &Code<'_>) -> Read {
    let folder = file.path.parent().unwrap_or(Path::new(""));
    let tokens = &code.tokens;
    let mut around: Vec<Goes> = Vec::new();
    let mut spots = Vec::new();
    let mut scripts = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        let goes = around.last().copied().unwrap_or(Goes::OnWith);
        match token.kind {
            "(" | "[" | "{" => around.push(match goes {
                Goes::OnWith => opened(&tokens[..at]),
                Goes::Away | Goes::Included => goes,
            }),
            ")" | "]" | "}" => {
                around.pop();
            }
            "string_content" if goes == Goes::Included => {
                if Path::new(token.text).extension().is_some_and(|it| it == "sh") {
                    scripts.push(folder.join(token.text));
                }
            }
            "string_content" | "escape_sequence" if goes == Goes::OnWith => {
                let piece = token.start..token.start + token.text.len();
                spots.extend(spots_in(text, piece, token.kind == "escape_sequence"));
            }
            _ => {}
        }
    }
    Read {
        path: file.path.display().to_string(),
        spots,
        scripts,
    }
}

/// Where what's written between the brackets opened after `before` goes: away after
/// `log::<level>!` or `.arg`/`.args`, into the build after `include_str!`, and otherwise on
/// with what's around it.
fn opened(before: &[Token<'_>]) -> Goes {
    let words: Vec<&str> = (before.iter().rev().take(4))
        .map(|token| match token.kind {
            "identifier" | "field_identifier" => token.text,
            kind => kind,
        })
        .collect();
    match words.as_slice() {
        ["!", _, "::", "log", ..] | ["arg" | "args", ".", ..] => Goes::Away,
        ["!", "include_str", ..] => Goes::Included,
        _ => Goes::OnWith,
    }
}
