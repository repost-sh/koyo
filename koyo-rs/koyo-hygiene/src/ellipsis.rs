mod parsed;
mod rust;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::ops::Range;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use crate::check::excerpt;
use crate::failure::Failure;
use crate::files::{Source, git};
use crate::language::Language;
use crate::pool::map_in_order;
use crate::process::{FileReport, Found};
use crate::rule::ELLIPSIS;
use crate::shipped;
use crate::text::{character_column, line_start};

use parsed::Text;

/// The character that says words were left out, which Koyo writes nowhere a person reads.
const HORIZONTAL_ELLIPSIS: char = '\u{2026}';

/// Where the phone app's source is, as git's pathspecs: the app and the package it's built of,
/// their tests left out.
const PHONE: [&str; 2] = ["koyo-swift/Koyo", "koyo-swift/KoyoKit/Sources"];

/// An ellipsis in text a person reads: where it stands, and the line of the file that holds it.
pub struct Spot {
    line: usize,
    column: usize,
    said: String,
}

impl Spot {
    /// The ellipsis `at` bytes into `text`, a file's.
    fn at(text: &str, at: usize) -> Self {
        Self {
            line: text[..at].matches('\n').count() + 1,
            column: character_column(text, at),
            said: excerpt(&text[line_start(text, at)..]),
        }
    }
}

/// The ellipsis check of the checkout at `root`, whose files git lists as `sources`. Every
/// string of each workspace crate's build, its tests left out, of the agent host and of the
/// phone app, and every word of the scripts a build carries, is text a person may read: the
/// same words reach the window, a chat (where an agent's tool answers show too) and a terminal.
/// Only a log line and another program's argument go where no person reads them. A crate root
/// git lists that's gone from the checkout, deleted and not yet committed, is no crate the build
/// compiles.
pub fn check(root: &Path, sources: &[Source]) -> Result<Vec<FileReport>, Failure> {
    let crate_roots: Vec<&str> = (sources.iter())
        .filter(|source| source.language == Language::Rust)
        .filter(|source| is_crate_root(&source.display) && source.path.is_file())
        .map(|source| source.display.as_str())
        .collect();
    let mut found = BTreeMap::new();
    let mut scripts = BTreeSet::new();
    for read in shipped::walk(root, &crate_roots, rust::read)? {
        scripts.extend(read.scripts);
        found.insert(read.path, read.spots);
    }
    let mut texts: Vec<(String, Text)> = (sources.iter())
        .filter_map(|source| Some((source.display.clone(), agent_host(source)?)))
        .collect();
    texts.extend(phone(root)?.into_iter().map(|path| (path, Text::Swift)));
    texts.extend((scripts.into_iter()).map(|script| (script.display().to_string(), Text::Shell)));
    let reads = map_in_order(&texts, |(path, kind)| read(root, path, *kind))
        .map_err(|failure| Failure::new("threads", failure))?;
    for (path, spots) in texts.iter().map(|(path, _)| path.clone()).zip(reads) {
        if let Some(spots) = spots? {
            found.insert(path, spots);
        }
    }
    let mut reports = Found::default();
    for (path, spots) in found {
        for spot in spots {
            reports.add(&path, spot.line, spot.column, &ELLIPSIS, spot.said);
        }
    }
    Ok(reports.reports())
}

/// Whether `path` is the root of a workspace crate's library or of one of its programs, as cargo
/// finds them: `src/lib.rs`, `src/main.rs`, `src/bin/<name>.rs` or `src/bin/<name>/main.rs`;
/// not its tests', examples', benches' or build script's.
fn is_crate_root(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    matches!(
        parts.as_slice(),
        ["koyo-rs", _, "src", "lib.rs" | "main.rs"]
            | ["koyo-rs", _, "src", "bin", _]
            | ["koyo-rs", _, "src", "bin", _, "main.rs"]
    )
}

/// What the agent host's source holds, read as `source` is written: the files of a koyo-js
/// package's `src`, its tests being in `test`.
fn agent_host(source: &Source) -> Option<Text> {
    let parts: Vec<&str> = source.display.split('/').collect();
    if !matches!(parts.as_slice(), ["koyo-js", _, "src", ..]) {
        return None;
    }
    match source.language {
        Language::TypeScript => Some(Text::TypeScript),
        Language::Tsx => Some(Text::Tsx),
        Language::Rust | Language::Swift => None,
    }
}

/// The phone app's Swift files git lists in the checkout at `root`.
fn phone(root: &Path) -> Result<Vec<String>, Failure> {
    let mut arguments = vec![
        "ls-files",
        "-z",
        "-co",
        "--exclude-standard",
        "--full-name",
        "--",
    ];
    arguments.extend(PHONE);
    let listing = git(Some(root), &arguments)?;
    let mut paths: Vec<String> = (listing.split(|&byte| byte == 0))
        .map(|name| Path::new(OsStr::from_bytes(name)))
        .filter(|path| path.extension() == Some(OsStr::new("swift")))
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// The ellipses in the file at `path` in the checkout at `root`, read as `kind`, or none when
/// git lists it but it's gone.
fn read(root: &Path, path: &str, kind: Text) -> Result<Option<Vec<Spot>>, Failure> {
    let text = match fs::read_to_string(root.join(PathBuf::from(path))) {
        Ok(text) => text,
        Err(failure) if failure.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(failure) => return Err(Failure::new(path, failure)),
    };
    let spots = parsed::spots(kind, &text).map_err(|failure| Failure::new(path, failure))?;
    Ok(Some(spots))
}

/// Where in `piece` an ellipsis starts: each U+2026, and each run of three dots or more.
fn marks(piece: &str) -> Vec<usize> {
    let mut marks = Vec::new();
    let mut dots = 0;
    for (offset, character) in piece.char_indices() {
        if character == '.' {
            dots += 1;
            if dots == 3 {
                marks.push(offset - 2);
            }
        } else {
            dots = 0;
            if character == HORIZONTAL_ELLIPSIS {
                marks.push(offset);
            }
        }
    }
    marks
}

/// Whether `escape`, as `\u{2026}` or `…`, stands for an ellipsis.
fn escapes_ellipsis(escape: &str) -> bool {
    let Some(hex) = escape.strip_prefix("\\u") else {
        return false;
    };
    let hex = hex
        .trim_start_matches('{')
        .trim_end_matches('}')
        .replace('_', "");
    u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) == Some(HORIZONTAL_ELLIPSIS)
}

/// The ellipses in the piece of a string at `piece` in `text`, written as it is or, for an
/// escape, as `escape` says.
fn spots_in(text: &str, piece: Range<usize>, escape: bool) -> Vec<Spot> {
    let offsets = if escape {
        if escapes_ellipsis(&text[piece.clone()]) {
            vec![0]
        } else {
            Vec::new()
        }
    } else {
        marks(&text[piece.clone()])
    };
    (offsets.into_iter())
        .map(|offset| Spot::at(text, piece.start + offset))
        .collect()
}
